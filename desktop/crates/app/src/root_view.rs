//! 应用外壳：登录页 / 已登录壳（顶部 header + 内容 + 底部 status bar）。
//!
//! 布局参考 Zed（xerj 取证）：透明 titlebar 与红绿灯同排、右上角账户头像 + 下拉、
//! footer 只放图标（悬停 tooltip）。会话来自 `cgc_platform::session`：未登录时
//! 整个窗口显示登录页（guard），登录成功后进入壳；登出在头像下拉里（同 Zed 的
//! sign out）。网络调用放后台线程，结果回主线程刷新。

use gpui_kit::component::button::Button;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::InteractiveElement;
use gpui_kit::*;

use std::sync::Arc;

use crate::chat_state::{load_chat_pref, load_selected_agent, save_chat_pref, save_selected_agent};
use crate::conversation_session::{ConnectionPhase, ConversationSession};
use crate::formula::render_markdown_with_math;
use cgc_agent_ui::conversation::ConversationThread;
use cgc_courses::catalog::{
    learning_context, CourseCatalogService, CourseDetailService, CourseSummary, CoursesApi,
    CoursesListState, FakeCoursesApi, HttpCoursesApi,
};
use cgc_courses::content::{CourseContentService, CourseContentState, MaterialKind};
use cgc_courses::notes::{CourseNotesService, FakeNotesApi, HttpNotesApi, NotesApi, NotesState};
use cgc_courses::projection::{LearningProjectionService, ProjectionState};
use cgc_events::detail::{EventDetail, EventDetailService, PriceMode};
use cgc_platform::paths::AppPaths;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cgc_events::enroll::{enrollment_error_key, EnrollmentRequest};
use cgc_events::enrollments::{
    EnrollmentsApi, FakeEnrollmentsApi, HttpEnrollmentsApi, MyEnrollmentRow, MyLearningRunRow,
};
use cgc_events::list::{
    EventListService, EventsApi, FakeEventsApi, HttpEventsApi, ListState, StatusFilter,
};
use cgc_events::orders::{is_terminal_status, parse_rfc3339_epoch, qr_code_url, OrdersApi};
use cgc_platform::acp::connection::{
    AcpHost, AcpHostConfig, CommandView, HostEvent, SessionSummary,
};
use cgc_platform::agent::detect::{detect_all, AgentStatus, DetectedAgent};
use cgc_platform::agent::dsh_runtime::ensure_dsh_home;
use cgc_platform::agent::launch::{
    build_launch_with_options, LaunchOptions, LaunchPlan, NodeRuntime,
};
use cgc_platform::agent::node_runtime::{HttpDownloader, NodeRuntimeManager};
use cgc_platform::events::{AppEvent, EventPublisher, MemoryEventBus};
use cgc_platform::mcp::credential::{
    issue_lease, revoke_saved_lease, FakeLearningHostApi, HttpLearningHostApi, KeychainVault,
    LearningHostApi, LeaseScope, McpError, MemoryVault, SecretVault,
};
use cgc_platform::mcp::inject::{build_mcp_server, mcp_endpoint, McpServerConfig};
use cgc_platform::registry::manifest::Registry;
use cgc_platform::routes::NavIcon;
use cgc_platform::session::{
    AuthError, SessionService, SessionState, SignedInSession, WechatLoginStatus,
};
use cgc_platform::workspace::{
    FakeWorkspaceApi, HttpWorkspaceApi, WorkspaceApi, WorkspaceListState, WorkspaceService,
};
use gpui_kit::assets::IconName as AssetIcon;
use gpui_kit::component::{
    avatar::Avatar,
    badge::Badge,
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyTitle},
    input::{InputEvent, InputState},
    kbd::Kbd,
    spinner::Spinner,
    status_bar::StatusBar,
    tag::Tag,
    tooltip::Tooltip,
    Icon, Sizable as _, Size as KitSize, TitleBar,
};

use crate::i18n::{default_language, translate, translate_registered, Key, Language};
use crate::icons::{brand_badge, BRAND_BADGE_SIZE};
use crate::qr::{encode as encode_qr, render_qr, QrError};
use crate::routing::{Route, RouteMatch, RouteRegistry};
use crate::settings_window::SettingsWindowView;
use crate::theme::{self, space, ThemePreference, RADIUS_LARGE, RADIUS_MEDIUM, RADIUS_SMALL};

mod agent_call_dispatch;
mod agent_icons;
mod agent_session;
mod controller;
mod enrollment_flow;
mod history_actions;
mod key_dispatch;
mod nav_copy;
mod notes;
mod offering_load;
mod page_context_build;
mod tab_lifecycle;
pub(crate) use history_actions::notify_history_changed;
pub(crate) use history_actions::notify_upgrade_notice;
pub use history_actions::register_history_root;
pub(crate) use history_actions::root_weak;
mod history_sidebar;
mod screens;
mod state;
mod terminal_panel;
mod update_banner;

#[cfg(all(test, cgc_ui_tests))]
mod footer_tests;
#[cfg(all(test, cgc_ui_tests))]
mod panel_memory_tests;
#[cfg(all(test, cgc_ui_tests))]
mod titlebar_tests;
#[cfg(all(test, cgc_ui_tests))]
mod upgrade_overlay_ui_tests;

/// UI 测试夹具：以演示账号进入 `SignedIn`（内存凭证存储，不碰 keychain）。
///
/// 凭据取自 `FakeAuthApi::demo()` 自身，调用点因此不出现密码字面量——密码实参
/// 写成字面量会被 CodeQL `rust/hard-coded-cryptographic-value` 判成硬编码凭证。
#[cfg(test)]
pub(in crate::root_view) fn demo_signed_in() -> SessionService {
    let api = cgc_platform::session::FakeAuthApi::demo();
    let session = api.demo_session().expect("fake demo session");
    let mut service = SessionService::new(
        Box::new(api),
        Box::new(cgc_platform::session::MemoryStore::default()),
    );
    service
        .adopt_signed_in(session)
        .expect("memory store persists");
    service
}

use state::{AgentRegistryFilter, RightPanel, ShellState, SiteTreeSection, TitleEditTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginField {
    Email,
    Password,
    ResetToken,
    NewPassword,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoginMode {
    Password,
    // 客户端入口已移交 Web 找回页；保留 Reset 是因为 controller 的表单状态机与
    // 邮件 token 重置 mutation 仍在（未来深链可能复用），删除会牵连登录流程。
    #[allow(dead_code)]
    Reset,
}

/// 登录页左侧的扫码状态。二维码常驻，不随模式切换消失。
#[derive(Clone, Debug, PartialEq, Eq)]
enum WechatLoginView {
    Idle,
    Starting,
    Ready {
        launch_url: String,
        approved: bool,
        expires_at: Option<String>,
        remaining_seconds: i64,
    },
    Expired,
    Failed(LoginError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoginError {
    Invalid,
    /// 登录标识不是邮箱：客户端只提供邮箱登录（手机号登录已下线）。
    EmailRequired,
    Network,
    Keychain,
    KeychainLinux,
    RateLimited,
    Reset,
    Wechat,
}

impl LoginError {
    fn from_auth_error(error: &AuthError) -> Self {
        match error {
            AuthError::InvalidCredentials => LoginError::Invalid,
            AuthError::Transport(_) | AuthError::Server(_) => LoginError::Network,
            AuthError::Storage(reason)
                if reason.contains("secret-tool") || reason.contains("libsecret") =>
            {
                LoginError::KeychainLinux
            }
            AuthError::Storage(_) => LoginError::Keychain,
            AuthError::Domain { code, .. } => match code.as_str() {
                "rate_limited" => LoginError::RateLimited,
                "invalid_or_expired_reset_token" => LoginError::Reset,
                "mini_web_login_expired"
                | "mini_web_login_cancelled"
                | "mini_web_login_consumed"
                | "mini_web_login_not_approved"
                | "mini_web_login_invalid"
                | "mini_web_login_account_conflict"
                | "mini_web_login_phone_required"
                | "mini_web_login_unavailable"
                | "mini_web_login_failed" => LoginError::Wechat,
                _ => LoginError::Network,
            },
        }
    }

    fn key(self) -> Key {
        match self {
            LoginError::Invalid => Key::AppAuthErrorInvalid,
            LoginError::EmailRequired => Key::AppAuthErrorEmail,
            LoginError::Network => Key::AppAuthErrorNetwork,
            LoginError::Keychain => Key::AppAuthErrorKeychain,
            LoginError::KeychainLinux => Key::AppAuthErrorKeychainLinux,
            LoginError::RateLimited => Key::AppAuthErrorRateLimited,
            LoginError::Reset => Key::AppAuthErrorReset,
            LoginError::Wechat => Key::AppAuthErrorWechat,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PaymentViewState {
    Idle,
    Creating,
    Qr {
        url: String,
        order_id: String,
        expire_at: Option<String>,
    },
    Paid,
    Terminal(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EnrollmentsListState {
    Idle,
    Loading,
    Ready,
    Empty,
    Failed(String),
}

#[derive(Clone)]
pub(in crate::root_view) struct SelectionPopover {
    pub(in crate::root_view) text: String,
    pub(in crate::root_view) position: Point<Pixels>,
    pub(in crate::root_view) target: crate::agent_call::LearningTarget,
    pub(in crate::root_view) source_material_id: Option<String>,
}

#[derive(Default)]
struct ChatUi {
    start_after_authorization: bool,
    title_override: Option<String>,
    auto_start_queued: bool,
    npx_cache_retry: bool,
    /// 统一历史列表（native threads.db + ACP conversations.db，按 updated_at 倒序）。
    history: Vec<crate::acp_history::HistoryEntry>,
    /// 从本地 history 打开 ACP 会话时，agent 回放的 thread（Ready 后替换本地内容）。
    replay: Option<ReplayState>,
    /// 外部 agent 无法恢复历史（load 失败 / 无回放）：展示本地记录 + 新建会话入口。
    resumed_without_history: bool,
    /// 本次历史恢复是否走 session/resume（不回放 UI 历史，本地记录即预期视图）。
    restore_via_resume: bool,
    /// DSH 运行时版本与测试矩阵的偏差（version, status）；仅 dsh 条目有值。
    dsh_version_info: Option<(String, cgc_platform::agent::dsh_runtime::DshVersionStatus)>,
    /// ACP transcript 防抖保存的世代号。
    acp_save_generation: u64,
    session: ConversationSession,
    agent: String,
    selected_agent: Option<String>,
    version: Option<String>,
    chat_scroll: ScrollHandle,
    input: String,
    composer_context: crate::composer_context::ComposerContext,
    /// 课程 CTA 在 ACP composer 上的 pending action；发送成功或手动移除即清除。
    pending_agent_call: Option<crate::agent_call::PendingAgentCall>,
    /// submit_learning_attempt 成功信号；drain 后触发学习投影刷新。
    learning_mutation: crate::learning_mutation::LearningMutationTracker,
    focused: bool,
    auto_prompted: bool,
    config_search: String,
    config_search_input: Option<Entity<InputState>>,
    config_search_subscription: Option<Subscription>,
    config_search_placeholder_language: Option<Language>,
    config_scroll: ScrollHandle,
    slash_selection: usize,
    slash_dismissed: bool,
    sessions: Vec<SessionSummary>,
    opened_from_history: bool,
    restore_id: Option<String>,
    configs_applied: bool,
    history_open: bool,
    guidance: Option<ChatGuidance>,
    load_retry_available: bool,
    /// 最近点了 Copy 的操作栏 key：短暂把复制图标换成 Check。
    copied_actions: Option<String>,
    copied_actions_serial: u64,
}

impl ChatUi {
    fn conversation_scope(&self) -> crate::page_context::ConversationScope {
        crate::page_context::ConversationScope::new(
            self.session.session_id.as_deref().unwrap_or("acp-pending"),
            self.selected_agent.as_deref().unwrap_or("acp"),
        )
    }
}

/// 从本地历史打开 ACP 会话时的回放状态：agent 通过 `session/load` 回放的历史
/// 先收在独立 thread 里，Ready 后按 `resume_decision` 决定替换本地内容或降级提示。
struct ReplayState {
    thread: ConversationThread,
    saw_events: bool,
    has_local_content: bool,
}

#[derive(Clone, Debug)]
struct ChatGuidance {
    detected: Vec<(String, String)>,
    node_found: Option<String>,
}

/// 全局标题栏高度：32px 品牌 badge + 上下留白，与三栏 header 解耦。
pub(crate) const TITLEBAR_HEIGHT: f32 = 44.0;

/// macOS 红绿灯左/上边距：系统按钮 14px，`TITLEBAR_HEIGHT` 内垂直居中。
pub(crate) const TRAFFIC_LIGHT_X: f32 = 9.0;
pub(crate) const TRAFFIC_LIGHT_Y: f32 = (TITLEBAR_HEIGHT - 14.0) / 2.0;

/// 红绿灯右侧给标题栏内容留的起点（Zed 的 macOS 26 取值 78，与窗口左侧同像素对齐）。
pub(crate) const TITLEBAR_LEFT_INSET: f32 = 78.0;

/// 自绘标题栏左侧内缩：macOS 让开红绿灯；全屏时红绿灯隐藏，内容顶到前面
/// （`TitleBar` 内部在全屏时会再补 12px）。
pub(crate) fn title_bar_left_inset(fullscreen: bool) -> Pixels {
    if fullscreen {
        px(0.0)
    } else if cfg!(target_os = "macos") {
        px(TITLEBAR_LEFT_INSET)
    } else {
        space(3)
    }
}

/// 三栏（Agent 面板 / Pane TabBar / 右 Dock）header 统一高度。
/// 中间 TabBar 内容 32px，加上上下各 2px；三栏共用保证水平分隔线对齐。
const COLUMN_HEADER_HEIGHT: f32 = 36.0;

const SLASH_CORE_COMMANDS: &[&str] = &[
    "plan",
    "mcp",
    "skills",
    "status",
    "review",
    "review-branch",
    "review-commit",
    "compact",
    "goal",
    "rename",
    "logout",
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct SlashCandidate {
    command_index: usize,
    group: &'static str,
    score: i32,
}

fn slash_query(input: &str) -> Option<&str> {
    let rest = input.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

fn fuzzy_score(query: &str, name: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let query = query.to_lowercase();
    let name = name.to_lowercase();
    if name == query {
        return Some(2000);
    }
    if name.starts_with(&query) {
        return Some(1000 - name.len() as i32);
    }
    if let Some(position) = name.find(&query) {
        return Some(600 - position as i32 - name.len() as i32);
    }
    let mut chars = name.chars();
    let mut gaps = 0;
    for expected in query.chars() {
        let mut found = false;
        for ch in chars.by_ref() {
            if ch == expected {
                found = true;
                break;
            }
            gaps += 1;
            if gaps > 12 {
                return None;
            }
        }
        if !found {
            return None;
        }
    }
    Some(300 - gaps - name.len() as i32)
}

fn slash_group(name: &str) -> &'static str {
    if SLASH_CORE_COMMANDS.contains(&name) {
        "Commands"
    } else {
        "Skills"
    }
}

fn group_order(group: &str) -> u8 {
    match group {
        "Commands" => 0,
        "Skills" => 1,
        _ => 2,
    }
}

fn slash_candidates(commands: &[CommandView], input: &str) -> Vec<SlashCandidate> {
    let Some(query) = slash_query(input) else {
        return Vec::new();
    };
    let mut candidates = commands
        .iter()
        .enumerate()
        .filter_map(|(command_index, command)| {
            fuzzy_score(query, &command.name).map(|score| SlashCandidate {
                command_index,
                group: slash_group(&command.name),
                score,
            })
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| group_order(left.group).cmp(&group_order(right.group)))
            .then_with(|| {
                commands[left.command_index]
                    .name
                    .cmp(&commands[right.command_index].name)
            })
    });
    candidates
}

struct ChatStartError {
    message: String,
    detected: Vec<(String, String)>,
    node_found: Option<String>,
}

struct PreparedChat {
    agent_id: String,
    agent_name: String,
    plan: LaunchPlan,
    server: McpServerConfig,
    /// 条目使用 openma DSH 运行时：恢复走 session/resume，并提示 dsh 版本偏差。
    dsh_required: bool,
    dsh_version_info: Option<(String, cgc_platform::agent::dsh_runtime::DshVersionStatus)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeSide {
    Left,
    Right,
}

struct ResizeGhost;

impl Render for ResizeGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 锁定标题编辑的提交目标；终端需要有 active 实例才能定位。
fn title_edit_target_for(
    content: screens::AgentPanelContent,
    active_terminal: Option<&str>,
) -> Option<TitleEditTarget> {
    match content {
        screens::AgentPanelContent::Terminal => {
            active_terminal.map(|id| TitleEditTarget::Terminal(id.to_string()))
        }
        screens::AgentPanelContent::Native => Some(TitleEditTarget::Native),
        screens::AgentPanelContent::External => Some(TitleEditTarget::External),
    }
}

pub struct RootView {
    state: ShellState,
}

impl std::ops::Deref for RootView {
    type Target = ShellState;

    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl std::ops::DerefMut for RootView {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

impl RootView {
    /// Settings 的充值入口是否可达（native 面板被偏好/环境关闭时不显示）。
    pub(crate) fn native_agent_available() -> bool {
        RootView::native_agent_enabled()
    }

    /// 启动时恢复历史侧栏开关（main 读取 preferences 后传入；默认关闭）。
    pub fn set_history_sidebar_persisted(&mut self, open: bool) {
        if open {
            self.history_sidebar =
                Some(crate::root_view::history_sidebar::HistorySidebar::default());
        }
    }

    pub fn new(registry: RouteRegistry) -> Self {
        Self {
            state: ShellState::new(registry),
        }
    }

    pub fn with_session(
        registry: RouteRegistry,
        language: Language,
        preference: ThemePreference,
        session: SessionService,
    ) -> Self {
        Self {
            state: ShellState::with_session(registry, language, preference, session),
        }
    }

    /// 测试/受控启动：固定起始路径，不读本机最近工作区记录。
    #[cfg(test)]
    pub(crate) fn with_session_from(
        registry: RouteRegistry,
        language: Language,
        preference: ThemePreference,
        session: SessionService,
        start_path: &str,
    ) -> Self {
        Self {
            state: ShellState::with_session_from(
                registry,
                language,
                preference,
                session,
                Some(start_path),
            ),
        }
    }

    pub fn initialize_chat_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.chat_input =
            Some(cx.new(|cx| cgc_agent_ui::message_editor::MessageEditor::new_state(window, cx)));
    }

    /// ACP 当前 agent 的展示名（未连接时用已选 agent id）。
    pub(in crate::root_view) fn acp_agent_label(&self) -> String {
        if !self.chat.agent.trim().is_empty() {
            self.chat.agent.clone()
        } else {
            self.chat
                .selected_agent
                .clone()
                .unwrap_or_else(|| "Agent".to_string())
        }
    }

    /// 没有标题时的默认标题：New {agent} Thread。
    fn new_thread_title_for(&self, agent: &str) -> String {
        match self.language {
            Language::Zh => format!("新建 {agent} 对话"),
            Language::En => format!("New {agent} Thread"),
        }
    }

    /// B4a-3b-2：native 面板接线唯一入口（host 注入在 controller 创建时完成）。
    fn native_panel_view(&self) -> Option<&Entity<crate::native_agent_view::NativeAgentView>> {
        self.native_agent_view.as_ref()
    }

    fn new_thread_title(&self) -> String {
        let agent = self.acp_agent_label();
        self.new_thread_title_for(&agent)
    }

    pub(in crate::root_view) fn agent_panel_title(&self, cx: &App) -> String {
        // 显示与编辑同源：终端内容由 active 实例决定（#1272）。
        match screens::panel_content(self) {
            screens::AgentPanelContent::Terminal => {
                let terminal_title = self.terminal_display_title(cx);
                screens::terminal_panel_title(terminal_title.as_deref().unwrap_or(""))
            }
            screens::AgentPanelContent::Native => {
                if let Some(view) = self.native_panel_view() {
                    let view = view.read(cx);
                    if view.is_empty_thread() {
                        return self.new_thread_title_for("CGC Agent");
                    }
                    return view.display_title();
                }
                self.new_thread_title_for("CGC Agent")
            }
            screens::AgentPanelContent::External => self
                .chat
                .title_override
                .clone()
                .or_else(|| crate::acp_history::thread_display_title(&self.chat.session.thread))
                .or_else(|| {
                    self.chat
                        .session
                        .session_id
                        .as_ref()
                        .and_then(|session_id| {
                            self.chat
                                .sessions
                                .iter()
                                .find(|session| &session.session_id == session_id)
                                .and_then(|session| session.title.clone())
                        })
                })
                .unwrap_or_else(|| self.new_thread_title()),
        }
    }

    fn ensure_agent_panel_title_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(input) = &self.agent_panel_title_input {
            return input.clone();
        }
        let title = self.agent_panel_title(cx);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
        self.agent_panel_title_subscription = Some(cx.subscribe_in(
            &input,
            window,
            |this, _input, event: &InputEvent, window, cx| {
                // 对齐 Zed：回车或失焦都提交（点别处保存）。
                match event {
                    InputEvent::PressEnter { .. } | InputEvent::Blur
                        if this.agent_panel_editing_title =>
                    {
                        this.commit_agent_panel_title(window, cx);
                    }
                    _ => {}
                }
            },
        ));
        self.agent_panel_title_input = Some(input.clone());
        input
    }

    pub(in crate::root_view) fn start_edit_agent_panel_title(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = self.agent_panel_title(cx);
        self.agent_panel_title_original = Some(title.clone());
        self.agent_panel_title_edit_target = title_edit_target_for(
            screens::panel_content(self),
            self.terminal_panel.active_id(),
        );
        let input = self.ensure_agent_panel_title_input(window, cx);
        input.update(cx, |state, cx| {
            state.set_value(title, window, cx);
            state.select_all(window, cx);
        });
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.agent_panel_editing_title = true;
        cx.notify();
    }

    pub(in crate::root_view) fn commit_agent_panel_title(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.agent_panel_title_input.clone() else {
            return;
        };
        let raw = input.read(cx).value().trim().to_string();
        let unchanged = self.agent_panel_title_original.as_deref() == Some(raw.as_str());
        self.agent_panel_title_original = None;
        // 目标在 start_edit 时锁定：期间切换/关闭实例，Blur 也不会写到新实例。
        let target = self.agent_panel_title_edit_target.take().or_else(|| {
            title_edit_target_for(
                screens::panel_content(self),
                self.terminal_panel.active_id(),
            )
        });
        if unchanged {
            // 只是点进来又点走：退出编辑，不固化 override。
            self.agent_panel_editing_title = false;
            cx.notify();
            return;
        }
        let title = if raw.is_empty() { None } else { Some(raw) };
        match target {
            Some(TitleEditTarget::Terminal(session_id)) => {
                // 终端重命名写 DB 的 custom_title，并同步实例状态：header 与侧栏共用同一个值。
                if let Err(error) = crate::acp_history::open_conversation_store()
                    .and_then(|store| store.rename_terminal_session(&session_id, title.as_deref()))
                {
                    log::warn!(target: "terminal", "重命名终端会话失败：{error}");
                }
                if let Some(terminal) = self.terminal_panel.get_mut(&session_id) {
                    terminal.custom_title = title;
                }
                self.chat.history = self.load_unified_history();
            }
            Some(TitleEditTarget::Native) => {
                if let Some(view) = self.native_panel_view() {
                    view.update(cx, |view, cx| view.set_title_override(title.clone(), cx));
                }
            }
            Some(TitleEditTarget::External) => {
                self.chat.title_override = title.clone();
                if let Some(session_id) = self.chat.session.session_id.clone() {
                    // Stage 3.3：用户重命名写 conversations.db 的 title_override，
                    // 列表展示 override 优先，agent 生成标题更新不会覆盖它。
                    if let Ok(store) = crate::acp_history::open_conversation_store() {
                        let thread_id = crate::acp_history::acp_thread_id(&session_id);
                        let _ = store.set_title_override(&thread_id, title.as_deref());
                    }
                    self.chat.history = self.load_unified_history();
                }
            }
            None => {}
        }
        self.agent_panel_editing_title = false;
        cx.notify();
    }

    /// 标题编辑时拦截 Esc：取消本次修改（Blur 会提交改动，所以必须先拦）。
    pub(in crate::root_view) fn handle_title_edit_escape(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.key != "escape" || !self.agent_panel_editing_title {
            return false;
        }
        self.cancel_agent_panel_title(window, cx);
        true
    }

    pub(in crate::root_view) fn cancel_agent_panel_title(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.agent_panel_title_original = None;
        self.agent_panel_title_edit_target = None;
        self.agent_panel_editing_title = false;
        cx.notify();
    }

    pub(in crate::root_view) fn regenerate_agent_panel_title(&mut self, cx: &mut Context<Self>) {
        if screens::panel_content(self) == screens::AgentPanelContent::Terminal {
            return;
        }
        if self.native_chat_mode && RootView::native_agent_enabled() {
            if let Some(view) = self.native_panel_view() {
                view.update(cx, |view, cx| view.regenerate_title(cx));
            }
        } else {
            self.chat.title_override = None;
            if let Some(session_id) = self.chat.session.session_id.clone() {
                if let Ok(store) = crate::acp_history::open_conversation_store() {
                    let thread_id = crate::acp_history::acp_thread_id(&session_id);
                    let _ = store.set_title_override(&thread_id, None);
                }
                self.chat.history = self.load_unified_history();
            }
        }
        cx.notify();
    }

    pub fn set_config_search_input(&mut self, input: Entity<InputState>) {
        self.state.chat.config_search_input = Some(input);
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 应用主题切换时同步终端配色；订阅常驻，终端打开与否由回调自行判断。
        if self.theme_subscription.is_none() {
            self.theme_subscription =
                Some(cx.observe_global::<gpui_kit::component::Theme>(|this, cx| {
                    this.sync_terminal_theme(cx)
                }));
        }
        if self.panel_restore_pending
            && self.session.signed_in().is_some()
            && self.native_scope.is_some()
        {
            self.panel_restore_pending = false;
            cx.defer_in(window, |this, window, cx| {
                this.restore_panel_intent(window, cx);
            });
        }
        let fullscreen = window.is_fullscreen() || window.is_simple_fullscreen();
        let previous_page = self.page_context.visible();
        self.refresh_page_context();
        let page_changed = previous_page != self.page_context.visible();
        // ADR-0029 §7：pending 目标已不指向当前页面（切 tab/换 issue/离开课程页）
        // 即清除，防止发送指向旧课程的动作。
        self.clear_stale_pending_agent_calls(cx);
        if let Some(view) = self.native_agent_view.clone() {
            view.update(cx, |view, cx| {
                view.set_language(self.language, cx);
                if page_changed {
                    cx.notify();
                }
            });
        }
        self.refresh_history_if_dirty(cx);
        register_history_root(cx.entity().downgrade());
        if self.chat_input_pending_clear {
            self.chat_input_pending_clear = false;
            if let Some(input) = self.chat_input.clone() {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        if let Some(input) = self.chat_input.clone() {
            let current = self.page_context.visible();
            self.chat
                .composer_context
                .ensure_auto(&input, current.as_ref(), window, cx);
        }
        let mode = theme::resolve(self.preference, window.appearance());
        let _ = mode;
        let palette = theme::palette_from_theme(cx);
        let language = self.language;
        let pane_header_visible = !self.state.tabs.is_empty() || self.state.pane_notice.is_some();
        let right_header_visible = matches!(
            self.state.right_panel,
            RightPanel::Outline | RightPanel::Notifications
        );
        let is_signed_in = self.is_signed_in();
        if is_signed_in && self.pending_link.as_deref() == Some("/settings") {
            self.pending_link = None;
            self.open_settings_window(cx);
        }
        self.clamp_open_panel_widths(window.viewport_size().width.as_f32());
        if self.key_interceptor.is_none() {
            let root = cx.entity().downgrade();
            let subscription = cx.intercept_keystrokes(move |event, window, cx| {
                if cgc_platform::api::upgrade_notice().is_some() {
                    cx.stop_propagation();
                    return;
                }
                let keystroke = event.keystroke.clone();
                let handled = root
                    .update(cx, |this, cx| {
                        this.is_upgrade_gate_active()
                            || this.handle_title_edit_escape(&keystroke, window, cx)
                            || this.handle_slash_keystroke(&keystroke, window, cx)
                    })
                    .unwrap_or(false);
                if handled {
                    cx.stop_propagation();
                }
            });
            self.key_interceptor = Some(subscription);
        }
        if let Some(input) = self.chat_input.clone() {
            if self.chat_input_subscription.is_none() {
                let subscription = cx.subscribe_in(
                    &input,
                    window,
                    |this, state, event: &InputEvent, window, cx| {
                        if this.is_upgrade_gate_active() {
                            return;
                        }
                        match event {
                            InputEvent::Change => {
                                this.chat.focused = true;
                                this.chat.input = crate::composer_context::command_text(
                                    &state.read(cx).content(),
                                );
                                this.chat.slash_selection = 0;
                                this.chat.slash_dismissed = false;
                                this.chat_input_pending_clear = false;
                                cx.notify();
                            }
                            InputEvent::PressEnter { shift, .. } if !shift => {
                                this.chat.input =
                                    crate::composer_context::user_text(&state.read(cx).content());
                                if this.send_chat(cx) {
                                    state.update(cx, |state, cx| state.set_value("", window, cx));
                                }
                                cx.notify();
                            }
                            InputEvent::Focus => {
                                this.chat.focused = true;
                                cx.notify();
                            }
                            InputEvent::Blur => {
                                this.chat.focused = false;
                                cx.notify();
                            }
                            _ => {}
                        }
                    },
                );
                self.chat_input_subscription = Some(subscription);
            }
        }
        if let Some(input) = self.chat.config_search_input.clone() {
            if self.chat.config_search_subscription.is_none() {
                let subscription = cx.subscribe_in(
                    &input,
                    window,
                    |this, state, event: &InputEvent, _window, cx| {
                        if let InputEvent::Change = event {
                            this.chat.config_search = state.read(cx).value().to_string();
                            cx.notify();
                        }
                    },
                );
                self.chat.config_search_subscription = Some(subscription);
            }
            if self.chat.config_search_placeholder_language != Some(language) {
                let placeholder = translate(language, Key::AgentChatChatSelectOption);
                input.update(cx, |input, cx| {
                    input.set_placeholder(placeholder, window, cx);
                });
                self.chat.config_search_placeholder_language = Some(language);
            }
        }
        if is_signed_in
            && self
                .current
                .as_ref()
                .is_some_and(|route_match| route_match.route.id == "app.agents")
            && !self.agent_registry_started
        {
            self.start_agent_registry_load(cx);
        }
        // HITL：没有可靠 GUI 自动化时，允许 QA 通过环境变量触发一次安装。
        if is_signed_in
            && self
                .current
                .as_ref()
                .is_some_and(|route_match| route_match.route.id == "app.agents")
            && !self.agent_auto_install_attempted
            && !self.agent_registry_rows.is_empty()
        {
            self.agent_auto_install_attempted = true;
            if let Ok(id) = std::env::var("CGC_AUTO_INSTALL_AGENT") {
                if !id.trim().is_empty() {
                    self.install_agent(id.trim(), cx);
                }
            }
        }
        let email = self
            .session
            .signed_in()
            .and_then(|session| session.email.clone())
            .unwrap_or_default();
        let language_label = translate(
            language,
            match language {
                Language::Zh => Key::AppLangZh,
                Language::En => Key::AppLangEn,
            },
        );
        let language_tooltip = translate(language, Key::AppLanguageToggle);
        let account_tooltip = translate(language, Key::AppAccountMenu);
        let sign_out_label = translate(language, Key::AppAuthSignOut);
        let signed_in_as = translate(language, Key::AppAuthSignedInAs);

        let language_icon = AssetIcon::Languages;
        self.maybe_start_update_check(cx);

        if is_signed_in {
            if !self.session_checked {
                self.session_checked = true;
                self.start_session_validation(cx);
            }
            if !self.workspaces_started
                && matches!(self.workspaces.state(), WorkspaceListState::Idle)
            {
                self.start_workspace_load(cx);
            }
            let workspaces_ready = !matches!(
                self.workspaces.state(),
                WorkspaceListState::Idle | WorkspaceListState::Loading
            );
            if workspaces_ready {
                self.sync_workspace_route(cx);
                self.sync_agent_workspace_scope(cx);
            }
            let current_id = self
                .current
                .as_ref()
                .map(|route_match| route_match.route.id);
            // 站点级页面（公开目录 / 我的学习 / 我的报名）不等工作区加载。
            let data_ready =
                workspaces_ready || !current_id.is_some_and(crate::routing::requires_workspace);
            if data_ready
                && matches!(
                    current_id,
                    Some("events.list") | Some("events.public_list") | Some("account.workspace")
                )
                && !self.events_started
                && matches!(self.events.state(), ListState::Idle)
            {
                self.start_events_load(cx, true);
            }
            if data_ready
                && matches!(
                    current_id,
                    Some("events.participations") | Some("courses.learning_home")
                )
                && !self.enrollments_started
                && matches!(self.enrollments_state, EnrollmentsListState::Idle)
            {
                self.start_enrollments_load(cx);
            }
            if data_ready
                && matches!(
                    current_id,
                    Some("events.detail") | Some("events.public_detail")
                )
            {
                if let Some(event_id) = self
                    .current
                    .as_ref()
                    .and_then(|route_match| route_match.params.get("id"))
                    .cloned()
                {
                    // 详情服务跨 route 复用：id 变了必须先清掉上一条，否则显示错对象。
                    if self.detail.event_id() != Some(event_id.as_str()) {
                        self.detail.reset();
                        self.detail_started = false;
                    }
                    if !self.detail_started && matches!(self.detail.state(), ListState::Idle) {
                        self.start_detail_load(cx, event_id);
                    }
                }
            }
            if data_ready
                && matches!(
                    current_id,
                    Some("courses.catalog")
                        | Some("courses.public_list")
                        | Some("account.workspace")
                )
                && !self.courses_started
                && matches!(self.courses.state(), CoursesListState::Idle)
            {
                self.start_courses_load(cx, true);
            }
            if data_ready
                && matches!(
                    current_id,
                    Some("courses.detail")
                        | Some("courses.public_detail")
                        | Some("courses.learning")
                        | Some("courses.public_learning")
                )
                && !self.course_detail_started
                && matches!(self.course_detail.state(), CoursesListState::Idle)
            {
                if let Some(course_id) = self
                    .current
                    .as_ref()
                    .and_then(|route_match| route_match.params.get("id"))
                    .cloned()
                {
                    self.start_course_detail_load(cx, course_id);
                }
            }
            if matches!(
                current_id,
                Some("courses.learning") | Some("courses.public_learning")
            ) && matches!(self.course_detail.state(), CoursesListState::Ready)
                && std::env::var("CGC_AUTO_CHAT").as_deref() == Ok("1")
                && matches!(self.chat.session.phase, ConnectionPhase::Idle)
            {
                self.start_chat(cx);
            }

            if data_ready
                && matches!(
                    current_id,
                    Some("courses.learning") | Some("courses.public_learning")
                )
                && matches!(self.course_detail.state(), CoursesListState::Ready)
                && matches!(self.content.state(), CourseContentState::Idle)
            {
                if let Some(course_id) = self
                    .current
                    .as_ref()
                    .and_then(|route_match| route_match.params.get("id"))
                    .cloned()
                {
                    self.start_content_load(cx, course_id);
                }
            }
            if matches!(
                current_id,
                Some("courses.learning")
                    | Some("courses.public_learning")
                    | Some("courses.detail")
                    | Some("courses.public_detail")
            ) && matches!(self.course_detail.state(), CoursesListState::Ready)
                && matches!(self.notes.state(), NotesState::Idle)
            {
                if let Some(course_id) = self
                    .current
                    .as_ref()
                    .and_then(|route_match| route_match.params.get("id"))
                    .cloned()
                {
                    self.start_notes_load(cx, course_id);
                }
            }
            if data_ready
                && matches!(
                    current_id,
                    Some("courses.learning") | Some("courses.public_learning")
                )
                && matches!(self.course_detail.state(), CoursesListState::Ready)
                && matches!(self.projection.state(), ProjectionState::Idle)
            {
                if let Some(course_id) = self
                    .current
                    .as_ref()
                    .and_then(|route_match| route_match.params.get("id"))
                    .cloned()
                {
                    self.start_projection_load(cx, course_id);
                }
            }
            if data_ready
                && self.right_panel_open
                && self.right_panel == RightPanel::SiteTree
                && !self.site_tree_query.trim().is_empty()
            {
                self.ensure_navigation_data(cx);
            }
        }

        let key_focus = self.ensure_key_focus(cx);
        if is_signed_in
            && window.focused(cx).is_none()
            && self.current.as_ref().is_some_and(|route_match| {
                matches!(
                    route_match.route.id,
                    "courses.detail" | "courses.public_detail" | "courses.public_learning"
                )
            })
        {
            window.focus(&key_focus, cx);
        }
        if !is_signed_in {
            window.focus(&key_focus, cx);
        }
        let mut root = div();
        if !is_signed_in {
            let login_card = match self.login_mode {
                LoginMode::Password => screens::render_login_split(
                    &mut screens::ScreenContext::new(&mut self.state),
                    language,
                    &palette,
                    cx,
                ),
                LoginMode::Reset => screens::render_reset_login_card(
                    &mut screens::ScreenContext::new(&mut self.state),
                    language,
                    &palette,
                    cx,
                ),
            };
            root = root
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(palette.canvas)
                .text_color(palette.ink)
                .font_family(theme::FONT_SANS)
                .text_size(px(14.0))
                .track_focus(&key_focus)
                .on_key_down(cx.listener(Self::handle_key))
                .child(
                    TitleBar::new()
                        .h(px(TITLEBAR_HEIGHT))
                        .on_close_window(cx.listener(|this, _, window, cx| {
                            this.handle_main_window_close(cx);
                            window.remove_window();
                        }))
                        .pl(title_bar_left_inset(fullscreen))
                        .bg(palette.canvas)
                        .border_color(palette.canvas),
                )
                .children(self.render_update_banner(language, &palette, cx))
                .child(
                    div()
                        .flex_1()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(login_card),
                )
                .child(self.render_footer(
                    language,
                    false,
                    language_icon,
                    language_label,
                    language_tooltip,
                    &palette,
                    cx,
                ));
            if let Some(notice) = self
                .upgrade_notice
                .clone()
                .or_else(cgc_platform::api::upgrade_notice)
            {
                root = root
                    .child(self.render_upgrade_overlay(&notice, language, &palette, window, cx));
            }
            root
        } else {
            root = root
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(palette.canvas)
                .text_color(palette.ink)
                .font_family(theme::FONT_SANS)
                .text_size(px(14.0))
                .track_focus(&key_focus)
                .on_key_down(cx.listener(Self::handle_shell_key))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        this.schedule_page_selection(window, cx);
                    }),
                )
                .child(
                    TitleBar::new()
                        .h(px(TITLEBAR_HEIGHT))
                        .on_close_window(cx.listener(|this, _, window, cx| {
                            this.handle_main_window_close(cx);
                            window.remove_window();
                        }))
                        .pl(title_bar_left_inset(fullscreen))
                        .pr(space(2))
                        .gap(space(1))
                        .bg(palette.frame)
                        .border_b_1()
                        .border_color(palette.line)
                        .child(
                            div()
                                .id("titlebar-brand")
                                .flex()
                                .items_center()
                                .h_full()
                                .pr(space(2))
                                .children(self.display_preferences.title_bar_brand.then(|| {
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            img(brand_badge())
                                                .w(px(BRAND_BADGE_SIZE))
                                                .h(px(BRAND_BADGE_SIZE))
                                                .flex_none(),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(15.0))
                                                .text_color(palette.ink)
                                                .child(translate(language, Key::AppName)),
                                        )
                                })),
                        )
                        .children(
                            self.display_preferences
                                .title_bar_breadcrumb
                                .then(|| div().w(px(1.0)).h(px(14.0)).bg(palette.line)),
                        )
                        .children(
                            self.display_preferences
                                .title_bar_breadcrumb
                                .then(|| self.render_breadcrumb_bar(language, &palette, cx)),
                        )
                        .child(div().flex_1())
                        .children(
                            self.display_preferences
                                .title_bar_notifications
                                .then(|| self.render_notifications_bell(language, &palette, cx)),
                        )
                        .child(self.render_account_menu_button(
                            &palette,
                            &email,
                            signed_in_as,
                            sign_out_label,
                            account_tooltip,
                            cx,
                        )),
                );
            if let Some(banner) = self.render_update_banner(language, &palette, cx) {
                root = root.child(banner);
            }
            {
                let agent_on_left = self.agent_panel_side == crate::preferences::PanelSide::Left;
                let dock_on_left = self.dock_side == crate::preferences::PanelSide::Left;
                let left_agent_group: Option<AnyElement> = agent_on_left.then(|| {
                    div()
                        .flex()
                        .flex_row()
                        .min_h(px(0.0))
                        .children(self.history_sidebar.is_some().then(|| {
                            self.render_history_sidebar(
                                crate::preferences::PanelSide::Left,
                                window,
                                cx,
                            )
                        }))
                        .children(self.agent_panel_open.then(|| {
                            screens::render_agent_panel(
                                &mut screens::ScreenContext::new(&mut self.state),
                                language,
                                &palette,
                                window,
                                cx,
                            )
                        }))
                        .children(self.agent_panel_open.then(|| {
                            render_panel_resize_handle(
                                ResizeSide::Left,
                                crate::preferences::PanelSide::Left,
                                &palette,
                                pane_header_visible,
                                cx,
                            )
                        }))
                        .into_any_element()
                });
                let left_dock_group: Option<AnyElement> = dock_on_left.then(|| {
                    div()
                        .flex()
                        .flex_row()
                        .min_h(px(0.0))
                        .children(self.right_panel_open.then(|| {
                            screens::render_right_dock(
                                &mut screens::ScreenContext::new(&mut self.state),
                                language,
                                &palette,
                                window,
                                cx,
                            )
                        }))
                        .children(self.right_panel_open.then(|| {
                            render_panel_resize_handle(
                                ResizeSide::Right,
                                crate::preferences::PanelSide::Left,
                                &palette,
                                pane_header_visible && right_header_visible,
                                cx,
                            )
                        }))
                        .into_any_element()
                });
                let right_dock_group: Option<AnyElement> = (!dock_on_left).then(|| {
                    div()
                        .flex()
                        .flex_row()
                        .min_h(px(0.0))
                        .children(self.right_panel_open.then(|| {
                            render_panel_resize_handle(
                                ResizeSide::Right,
                                crate::preferences::PanelSide::Right,
                                &palette,
                                pane_header_visible && right_header_visible,
                                cx,
                            )
                        }))
                        .children(self.right_panel_open.then(|| {
                            screens::render_right_dock(
                                &mut screens::ScreenContext::new(&mut self.state),
                                language,
                                &palette,
                                window,
                                cx,
                            )
                        }))
                        .into_any_element()
                });
                let right_agent_group: Option<AnyElement> = (!agent_on_left).then(|| {
                    div()
                        .flex()
                        .flex_row()
                        .min_h(px(0.0))
                        .children(self.agent_panel_open.then(|| {
                            render_panel_resize_handle(
                                ResizeSide::Left,
                                crate::preferences::PanelSide::Right,
                                &palette,
                                pane_header_visible,
                                cx,
                            )
                        }))
                        .children(self.agent_panel_open.then(|| {
                            screens::render_agent_panel(
                                &mut screens::ScreenContext::new(&mut self.state),
                                language,
                                &palette,
                                window,
                                cx,
                            )
                        }))
                        .children(self.history_sidebar.is_some().then(|| {
                            self.render_history_sidebar(
                                crate::preferences::PanelSide::Right,
                                window,
                                cx,
                            )
                        }))
                        .into_any_element()
                });
                root = root.child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .children(left_agent_group)
                        .children(left_dock_group)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .min_h(px(0.0))
                                .children(Some(screens::render_pane_tabs(
                                    &mut screens::ScreenContext::new(&mut self.state),
                                    &palette,
                                    cx,
                                )))
                                .child(screens::render_pane_notices(
                                    &mut screens::ScreenContext::new(&mut self.state),
                                    &palette,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .id("content-scroll")
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(|this, _, window, cx| {
                                                this.page_context.begin_selection();
                                                // 页面正文接管焦点：否则聊天输入框保持 focused，
                                                // 选中正文时会被 build_selection_popover 的守卫吞掉。
                                                this.chat.focused = false;
                                                let focus = this.ensure_key_focus(cx);
                                                window.focus(&focus, cx);
                                            }),
                                        )
                                        .on_key_up(cx.listener(|this, _, window, cx| {
                                            this.page_context.begin_selection();
                                            this.schedule_page_selection(window, cx);
                                        }))
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .p(space(6))
                                        .overflow_y_scroll()
                                        .child(
                                            if matches!(
                                                self.workspaces.state(),
                                                WorkspaceListState::Empty
                                            ) && self.current.as_ref().is_some_and(
                                                |route_match| {
                                                    crate::routing::requires_workspace(
                                                        route_match.route.id,
                                                    )
                                                },
                                            ) {
                                                self.render_workspace_empty(language, &palette)
                                            } else {
                                                match self
                                                    .current
                                                    .as_ref()
                                                    .map(|route_match| route_match.route.id)
                                                {
                                                    Some("account.workspace") => {
                                                        screens::render_workspace_overview(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("events.list")
                                                    | Some("events.public_list") => {
                                                        screens::render_events_list(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("events.detail")
                                                    | Some("events.public_detail") => {
                                                        screens::render_detail(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("app.settings") => {
                                                        screens::render_settings(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("app.agents") => {
                                                        screens::render_agent_registry(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("courses.catalog")
                                                    | Some("courses.public_list") => {
                                                        screens::render_courses_list(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("courses.learning_home") => {
                                                        screens::render_learning_home(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("events.participations") => {
                                                        screens::render_participations(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("courses.detail")
                                                    | Some("courses.public_detail") => {
                                                        screens::render_course_detail(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    Some("courses.learning")
                                                    | Some("courses.public_learning") => {
                                                        let active_issue = self
                                                            .active_issue_tab()
                                                            .map(|(course_id, issue_id)| {
                                                                (
                                                                    course_id.to_string(),
                                                                    issue_id.to_string(),
                                                                )
                                                            });
                                                        match active_issue {
                                                    Some((course_id, issue_id)) => {
                                                        screens::render_issue_card(
                                                            &mut screens::ScreenContext::new(
                                                                &mut self.state,
                                                            ),
                                                            &course_id,
                                                            &issue_id,
                                                            language,
                                                            &palette,
                                                            cx,
                                                        )
                                                    }
                                                    None => screens::render_course_learning(
                                                        &mut screens::ScreenContext::new(
                                                            &mut self.state,
                                                        ),
                                                        language,
                                                        &palette,
                                                        cx,
                                                    ),
                                                }
                                                    }
                                                    _ => {
                                                        self.render_content(language, &palette, cx)
                                                    }
                                                }
                                            },
                                        ),
                                ),
                        )
                        .children(right_dock_group)
                        .children(right_agent_group),
                );
            }
            root = root.child(self.render_footer(
                language,
                true,
                language_icon,
                language_label,
                language_tooltip,
                &palette,
                cx,
            ));
            if let Some(popover) = self.selection_popover.clone() {
                root = root.child(self.render_selection_popover(popover, window, cx));
            }
            if let Some(notice) = self
                .upgrade_notice
                .clone()
                .or_else(cgc_platform::api::upgrade_notice)
            {
                root = root
                    .child(self.render_upgrade_overlay(&notice, language, &palette, window, cx));
            }
            root
        }
    }
}

impl RootView {
    fn schedule_page_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let text = gpui_kit::base::TextSelection::selected_text(window, cx);
            let position = window.mouse_position();
            let _ = root.update(cx, |this, cx| {
                this.page_context.capture_selection(text.clone());
                this.selection_popover = this.build_selection_popover(&text, position);
                this.selection_material_id = None;
                if let Some(view) = this.native_agent_view.clone() {
                    view.update(cx, |_, cx| cx.notify());
                }
                cx.notify();
            });
        });
    }

    /// 选区动作目标：当前 objective；未选中 objective 时挂到 issue。
    fn selection_target(&self) -> Option<crate::agent_call::LearningTarget> {
        let page = self.page_context.visible();
        let course = page.as_ref()?.course.as_ref()?;
        let unit = course.unit.as_ref()?;
        let revision = course
            .revision
            .map(|value| value.to_string())
            .unwrap_or_else(|| "unversioned".into());
        let scope = format!("{}:{}:{}", course.id, revision, unit.id);
        let objective = self.selected_objective.get(&scope).map(String::as_str);

        if let Some(material_id) = self.selection_material_id.clone() {
            return Some(crate::agent_call::LearningTarget::Material {
                course_id: course.id.clone(),
                revision: course.revision,
                issue_id: unit.id.clone(),
                objective_id: objective.map(str::to_string),
                material_id,
            });
        }

        crate::agent_call::selection_target(page.as_ref(), objective)
    }

    fn build_selection_popover(
        &self,
        text: &str,
        position: Point<Pixels>,
    ) -> Option<SelectionPopover> {
        if self.chat.focused || text.trim().is_empty() {
            return None;
        }
        let on_learning_page = self.current.as_ref().is_some_and(|route| {
            matches!(
                route.route.id,
                "courses.learning" | "courses.public_learning"
            )
        });
        if !on_learning_page {
            return None;
        }
        let target = self.selection_target()?;
        let mut text = text.trim().to_string();
        if text.chars().count() > 4000 {
            text = text.chars().take(4000).collect::<String>();
            text.push('…');
        }
        Some(SelectionPopover {
            text,
            position,
            target,
            source_material_id: self.selection_material_id.clone(),
        })
    }

    /// 选中文字后的浮动动作条：Positioner 负责视口夹紧/翻转，deferred 负责盖在
    /// 页面滚动容器之上；点击外部关闭。
    fn render_selection_popover(
        &self,
        popover: SelectionPopover,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = theme::palette_from_theme(cx);
        let language = self.language;
        let root = cx.entity().downgrade();

        let explain_call = crate::agent_call::AgentCall::from_selection(
            cgc_courses::content::AgentIntent::Explain,
            popover.target.clone(),
            popover.text.clone(),
        );
        let summarize_call = crate::agent_call::AgentCall::from_selection(
            cgc_courses::content::AgentIntent::Summarize,
            popover.target.clone(),
            popover.text.clone(),
        );
        let explain_prompt =
            translate(language, Key::CoursesLearningAgentPromptExplain).to_string();
        let summarize_prompt =
            translate(language, Key::CoursesLearningAgentPromptSummarize).to_string();
        let explain_label = translate(language, Key::CoursesLearningSelectionExplain).to_string();
        let summarize_label =
            translate(language, Key::CoursesLearningSelectionSummarize).to_string();
        let copy_label = translate(language, Key::CoursesLearningSelectionCopy).to_string();

        let explain_root = root.clone();
        let explain_button = Button::new("selection-explain")
            .xsmall()
            .label(explain_label.clone())
            .on_click(move |_, window, cx| {
                let _ = explain_root.update(cx, |this, cx| {
                    this.apply_agent_call(
                        explain_call.clone(),
                        explain_prompt.clone(),
                        explain_label.clone(),
                        window,
                        cx,
                    );
                    this.selection_popover = None;
                    cx.notify();
                });
            });
        let summarize_root = root.clone();
        let summarize_button = Button::new("selection-summarize")
            .xsmall()
            .label(summarize_label.clone())
            .on_click(move |_, window, cx| {
                let _ = summarize_root.update(cx, |this, cx| {
                    this.apply_agent_call(
                        summarize_call.clone(),
                        summarize_prompt.clone(),
                        summarize_label.clone(),
                        window,
                        cx,
                    );
                    this.selection_popover = None;
                    cx.notify();
                });
            });
        let add_label = translate(language, Key::CoursesLearningNotesAdd).to_string();
        let add_text = popover.text.clone();
        let add_source = popover.source_material_id.clone();
        let add_target = popover.target.clone();
        let add_root = root.clone();
        let add_button = Button::new("selection-add-note")
            .xsmall()
            .label(add_label)
            .on_click(move |_, _, cx| {
                let _ = add_root.update(cx, |this, cx| {
                    this.add_note_from_selection(
                        add_text.clone(),
                        add_source.clone(),
                        add_target.clone(),
                        cx,
                    );
                });
            });

        let copy_text = popover.text.clone();
        let copy_root = root.clone();
        let copy_button = Button::new("selection-copy")
            .xsmall()
            .label(copy_label)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                let _ = copy_root.update(cx, |this, cx| {
                    this.selection_popover = None;
                    cx.notify();
                });
            });

        let card = div()
            .id("selection-popover")
            .test_support()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded(px(RADIUS_MEDIUM))
            .border_1()
            .border_color(palette.line)
            .bg(palette.card)
            .shadow_sm()
            .children([explain_button, summarize_button, add_button, copy_button]);

        let dismiss_root = cx.entity().downgrade();
        let dismiss = deferred(
            gpui_kit::base::Positioner::corner(Anchor::TopLeft, gpui_kit::point(px(0.0), px(0.0)))
                .margin(px(0.0))
                .occlude()
                .child(
                    div()
                        .id("selection-popover-dismiss")
                        .test_support()
                        .w(window.viewport_size().width)
                        .h(window.viewport_size().height)
                        .bg(transparent_black())
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let _ = dismiss_root.update(cx, |this, cx| {
                                this.selection_popover = None;
                                cx.notify();
                            });
                        }),
                ),
        )
        .with_priority(gpui_kit::base::POPUP_PRIORITY - 1);

        let positioned = deferred(
            gpui_kit::base::Positioner::corner(Anchor::TopLeft, popover.position)
                .margin(px(8.0))
                .occlude()
                .child(card),
        )
        .with_priority(gpui_kit::base::POPUP_PRIORITY);

        div()
            .children([dismiss.into_any_element(), positioned.into_any_element()])
            .into_any_element()
    }

    /// 窗口变窄或恢复旧宽度时，保证两侧 panel 不会把中心压到 320px 以下。
    fn clamp_open_panel_widths(&mut self, viewport: f32) {
        if !self.agent_panel_open || !self.right_panel_open {
            return;
        }
        let available = (viewport - 320.0).max(500.0);
        let agent_min = *crate::preferences::AGENT_PANEL_WIDTH_RANGE.start() as f32;
        let dock_min = *crate::preferences::DOCK_WIDTH_RANGE.start() as f32;
        let mut excess = self.agent_panel_width + self.right_panel_width - available;
        if excess <= 0.0 {
            return;
        }
        let right_shrink = (self.right_panel_width - dock_min).max(0.0).min(excess);
        self.right_panel_width -= right_shrink;
        excess -= right_shrink;
        if excess > 0.0 {
            let agent_shrink = (self.agent_panel_width - agent_min).max(0.0).min(excess);
            self.agent_panel_width -= agent_shrink;
        }
    }

    fn render_notifications_bell(
        &self,
        language: Language,
        palette: &theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let unread = self.notification_unread_count();
        let active = self.right_panel_open && self.right_panel == RightPanel::Notifications;
        let icon = if unread > 0 {
            AssetIcon::BellDot
        } else {
            AssetIcon::Bell
        };
        let label = translate(language, Key::AppNotificationsTitle);
        let tooltip = label.to_string();
        use gpui_kit::component::button::{Button, ButtonVariants as _};

        let tint = if active {
            palette.accent
        } else {
            palette.ink_3
        };
        // Badge 的计数是绝对定位、会画出子元素边界；Button 的内容层是
        // overflow_hidden，所以 Badge 必须包在 Button 外层，否则角标被裁掉。
        div()
            .mr(px(7.0))
            .child(
                Badge::new()
                    .count(unread)
                    .max(9)
                    .with_size(gpui_kit::component::Size::Small)
                    .child(
                        Button::new("notifications-toggle")
                            .icon(Icon::default().path(icon.path()).text_color(tint).small())
                            .ghost()
                            .with_size(KitSize::Size(px(26.0)))
                            .size(px(26.0))
                            .px(px(0.0))
                            .py(px(0.0))
                            .rounded(px(RADIUS_MEDIUM))
                            .accessibility_label(label)
                            .tooltip(tooltip.clone())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_notifications(cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_content(
        &self,
        language: Language,
        palette: &theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let content = match &self.current {
            Some(route_match) => div()
                .flex()
                .flex_col()
                .gap(space(2))
                .child(
                    div()
                        .text_size(px(24.0))
                        .text_color(palette.ink)
                        .child(translate_registered(language, route_match.route.title_key)),
                )
                .child(
                    div()
                        .text_color(palette.ink_3)
                        .child(translate(language, Key::AppPlaceholderBody)),
                )
                .into_any_element(),
            None => div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(space(2))
                .child(
                    div()
                        .text_size(px(22.0))
                        .text_color(palette.ink)
                        .child(translate(language, Key::AppEmptyTitle)),
                )
                .child(
                    div()
                        .text_color(palette.ink_3)
                        .child(translate(language, Key::AppEmptyBody)),
                )
                .into_any_element(),
        };
        match &self.native_agent_highlight {
            Some(highlight) => {
                let header = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(space(2))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(palette.ink_2)
                            .child(format!(
                                "Agent 高亮：{}:{}-{}",
                                highlight.path, highlight.start_line, highlight.end_line
                            )),
                    )
                    .child(
                        div()
                            .id("native-agent-highlight-close")
                            .role(Role::Button)
                            .aria_label("关闭高亮")
                            .text_size(px(11.0))
                            .text_color(palette.ink_3)
                            .child("关闭")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.clear_native_agent_highlight(cx)),
                            ),
                    );
                let body = if let Some(error) = &highlight.error {
                    div()
                        .text_size(px(11.0))
                        .text_color(palette.danger)
                        .child(format!("无法读取文件：{error}"))
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .children(highlight.preview.iter().map(|(line_number, text)| {
                            let highlighted = *line_number >= highlight.start_line
                                && *line_number <= highlight.end_line;
                            let row = div()
                                .flex()
                                .flex_row()
                                .gap(space(1))
                                .text_size(px(11.0))
                                .child(
                                    div()
                                        .w(px(36.0))
                                        .text_color(palette.ink_3)
                                        .child(format!("{line_number}")),
                                )
                                .child(
                                    div()
                                        .text_color(if highlighted {
                                            palette.ink
                                        } else {
                                            palette.ink_2
                                        })
                                        .child(text.clone()),
                                );
                            if highlighted {
                                row.bg(palette.soft)
                            } else {
                                row
                            }
                        }))
                        .into_any_element()
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(space(1))
                    .p(space(2))
                    .rounded(px(RADIUS_MEDIUM))
                    .border_1()
                    .border_color(palette.line)
                    .bg(palette.card)
                    .child(header)
                    .child(body)
                    .child(content)
                    .into_any_element()
            }
            None => content,
        }
    }

    fn render_workspace_empty(
        &mut self,
        language: Language,
        palette: &theme::Palette,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(space(2))
            .child(
                div()
                    .text_size(px(24.0))
                    .text_color(palette.ink)
                    .child(translate(language, Key::AppSettingsTitle)),
            )
            .child(
                Empty::new()
                    .header(
                        EmptyHeader::new()
                            .title(
                                EmptyTitle::new()
                                    .child(translate(language, Key::AppWorkspaceEmptyTitle)),
                            )
                            .description(
                                EmptyDescription::new()
                                    .child(translate(language, Key::AppWorkspaceEmptyGuidance)),
                            ),
                    )
                    .text_color(palette.ink),
            )
            .into_any_element()
    }

    fn render_workspace_switcher(
        &mut self,
        language: Language,
        palette: &theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::button::{Button, ButtonVariants as _};
        use gpui_kit::component::Disableable as _;

        let palette = *palette;
        let label = self
            .workspaces
            .current()
            .map(|workspace| workspace.name.clone())
            .unwrap_or_else(|| translate(language, Key::AppWorkspaceSwitch).to_string());
        let overview_root = cx.entity().downgrade();
        let switch_root = cx.entity().downgrade();
        let state = self.workspaces.state().clone();
        let current_id = self
            .workspaces
            .current()
            .map(|workspace| workspace.id.clone());
        let rows = self
            .workspaces
            .workspaces()
            .iter()
            .map(|workspace| {
                let roles = workspace
                    .my_role_names
                    .iter()
                    .map(|role| workspace_role_label(language, role))
                    .collect::<Vec<_>>()
                    .join(" · ");
                (
                    workspace.id.clone(),
                    workspace.name.clone(),
                    roles,
                    current_id.as_deref() == Some(workspace.id.as_str()),
                )
            })
            .collect::<Vec<_>>();

        let loading = matches!(
            state,
            WorkspaceListState::Idle | WorkspaceListState::Loading
        );
        let trigger = Button::new("workspace-menu-toggle")
            .icon(
                Icon::default()
                    .path(AssetIcon::ChevronDown.path())
                    .text_color(palette.ink_3),
            )
            .ghost()
            .xsmall()
            .accessibility_label(translate(language, Key::AppWorkspaceSwitch))
            // 菜单内容在打开时构建并缓存到 dismiss；加载中打开会永远停在
            // “加载中”，所以 Idle/Loading 直接禁用触发器（失败/空态仍可查看）。
            .disabled(loading)
            .tooltip(if loading {
                translate(language, Key::AppWorkspaceLoading)
            } else {
                translate(language, Key::AppWorkspaceSwitch)
            })
            .dropdown_menu(move |menu, _window, _cx| {
                let mut menu = menu.item(PopupMenuItem::label(translate(
                    language,
                    Key::AppWorkspaceSwitch,
                )));
                match state {
                    WorkspaceListState::Idle | WorkspaceListState::Loading => menu.item(
                        PopupMenuItem::label(translate(language, Key::AppWorkspaceLoading)),
                    ),
                    WorkspaceListState::Failed(_) => {
                        let retry_root = switch_root.clone();
                        menu.item(
                            PopupMenuItem::element(move |_, _| {
                                div()
                                    .text_color(palette.danger)
                                    .child(translate(language, Key::AppWorkspaceError))
                            })
                            .disabled(true),
                        )
                        .item(
                            PopupMenuItem::label(translate(language, Key::AppWorkspaceRetry))
                                .on_click(move |_, _, cx| {
                                    let _ = retry_root
                                        .update(cx, |root, cx| root.retry_workspace_load(cx));
                                }),
                        )
                    }
                    WorkspaceListState::Empty => menu.item(PopupMenuItem::label(translate(
                        language,
                        Key::AppWorkspaceEmpty,
                    ))),
                    WorkspaceListState::Ready => {
                        for (workspace_id, name, roles, selected) in rows.iter().cloned() {
                            let root = switch_root.clone();
                            menu = menu.item(
                                PopupMenuItem::element(move |_, _| {
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(div().child(name.clone()))
                                        .children((!roles.is_empty()).then(|| {
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(palette.ink_3)
                                                .child(roles.clone())
                                        }))
                                })
                                .checked(selected)
                                .on_click(move |_, _, cx| {
                                    let _ = root.update(cx, |this, cx| {
                                        this.switch_workspace(&workspace_id, cx);
                                        cx.notify();
                                    });
                                }),
                            );
                        }
                        menu
                    }
                }
            });

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(1.0))
            .child(
                Button::new("workspace-overview-link")
                    .label(label)
                    .ghost()
                    .xsmall()
                    .accessibility_label(translate(language, Key::AccountWorkspaceTitle))
                    .on_click(move |_, _, cx| {
                        let _ = overview_root.update(cx, |this, cx| {
                            let path = this
                                .workspace_path("")
                                .unwrap_or_else(|| "/learning".to_string());
                            this.navigate(&path);
                            cx.notify();
                        });
                    }),
            )
            .child(trigger)
            .into_any_element()
    }

    /// 右上角账户头像：Kit `Button` 触发器 + 下拉菜单（Zed 的
    /// `ButtonLike` + `PopoverMenu` 同构）。菜单状态由 Kit 自己管，
    /// 点外/Esc/点项都会关闭。
    fn render_account_menu_button(
        &self,
        palette: &theme::Palette,
        email: &str,
        signed_in_as: &'static str,
        sign_out_label: &'static str,
        account_tooltip: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = self.language;
        let palette = *palette;
        use gpui_kit::component::button::{Button, ButtonVariants as _};
        let settings_root = cx.entity().downgrade();
        let sign_out_root = cx.entity().downgrade();
        let menu_email = email.to_string();
        let menu_signed_in_as = signed_in_as;
        let menu_sign_out = sign_out_label;
        Button::new("account-toggle")
            .child(
                Avatar::new()
                    .name(email.to_string())
                    .with_size(KitSize::Small),
            )
            .ghost()
            .with_size(KitSize::Size(px(24.0)))
            // 有 child 的 Button 只按 size 加水平内边距（24*0.2=4.8），
            // 会把 24px 头像撑成 33.6×24 的胶囊；这里显式收回成 30×30。
            .px(px(3.0))
            .py(px(3.0))
            .rounded(px(RADIUS_SMALL))
            .accessibility_label(account_tooltip)
            .tooltip(account_tooltip)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                let header = format!("{menu_signed_in_as} {menu_email}");
                let settings_root = settings_root.clone();
                let sign_out_root = sign_out_root.clone();
                menu.item(PopupMenuItem::element(move |_, _| {
                    div()
                        .text_size(px(10.0))
                        .text_color(palette.ink_3)
                        .child(header.clone())
                }))
                .item(PopupMenuItem::separator())
                .item(
                    PopupMenuItem::element(move |_, _| {
                        div()
                            .flex()
                            .w_full()
                            .justify_between()
                            .gap(space(2))
                            .child(translate(language, Key::AppSettingsTitle))
                            .child(shortcut_kbd(if cfg!(target_os = "macos") {
                                "cmd-,"
                            } else {
                                "ctrl-,"
                            }))
                    })
                    .on_click(move |_, _, cx| {
                        let _ = settings_root.update(cx, |this, cx| {
                            this.open_settings_window(cx);
                        });
                    }),
                )
                .item(PopupMenuItem::separator())
                .item(
                    PopupMenuItem::new(menu_sign_out.to_string()).on_click(move |_, _, cx| {
                        let _ = sign_out_root.update(cx, |this, cx| {
                            this.sign_out(cx);
                        });
                    }),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_footer(
        &self,
        language: Language,
        include_nav: bool,
        language_icon: AssetIcon,
        language_label: &'static str,
        language_tooltip: &'static str,
        palette: &theme::Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::button::{Button, ButtonVariants as _};

        // 左侧：一级导航图标；右侧：主题/语言工具。版本号只放设置/关于，不进 footer。
        let root_weak = cx.entity().downgrade();
        let shortcut = if cfg!(target_os = "macos") {
            "⌘J"
        } else {
            "Ctrl+J"
        };
        let palette = *palette;
        // Footer 图标按钮统一走 Kit `Button`：`ghost` 变体吃主题的 hover 面，
        // 图标色沿用 palette（激活 accent / 常态 ink_3），尺寸保持 22px。
        let icon_button = |id: &'static str,
                           icon: AssetIcon,
                           active: bool,
                           label: SharedString,
                           tooltip: SharedString| {
            let tint = if active {
                palette.accent
            } else {
                palette.ink_3
            };
            Button::new(id)
                .icon(Icon::default().path(icon.path()).text_color(tint))
                .ghost()
                .with_size(KitSize::Size(px(22.0)))
                .rounded(px(RADIUS_SMALL))
                .accessibility_label(label)
                .tooltip(tooltip)
        };
        let agent_toggle = include_nav.then(|| {
            icon_button(
                "agent-panel-toggle",
                nav_icon(NavIcon::Companion),
                self.agent_panel_open,
                "Agent".into(),
                format!("Agent · {shortcut}").into(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_agent_panel(cx);
            }))
            .context_menu({
                let root = root_weak.clone();
                let side = self.agent_panel_side;
                move |menu, _, _| {
                    render_panel_status_bar_menu(
                        menu,
                        language,
                        StatusBarMenuTarget::Agent,
                        side,
                        root.clone(),
                    )
                }
            })
            .into_any_element()
        });
        let history_toggle = include_nav.then(|| {
            let active = self.history_sidebar.is_some();
            icon_button(
                "chat-history-toggle",
                AssetIcon::Clock,
                active,
                "历史对话".into(),
                "历史对话".into(),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle_history_sidebar(cx);
            }))
            .context_menu({
                let root = root_weak.clone();
                move |menu, _, _| {
                    render_hide_button_menu(
                        menu,
                        language,
                        state::StatusBarButton::History,
                        root.clone(),
                    )
                }
            })
            .into_any_element()
        });
        let panel_toggle = |id: &'static str,
                            label: SharedString,
                            icon: AssetIcon,
                            active: bool,
                            panel: RightPanel,
                            target: StatusBarMenuTarget,
                            side: crate::preferences::PanelSide,
                            root: WeakEntity<Self>| {
            icon_button(id, icon, active, label.clone(), label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_right_panel(panel, cx);
                }))
                .context_menu(move |menu, _, _| {
                    render_panel_status_bar_menu(menu, language, target, side, root.clone())
                })
                .into_any_element()
        };
        let site_tree_active = self.right_panel_open && self.right_panel == RightPanel::SiteTree;
        let outline_active = self.right_panel_open && self.right_panel == RightPanel::Outline;
        let site_tree_toggle = panel_toggle(
            "site-tree-toggle",
            translate(language, Key::WorkspaceSiteTreeTitle).into(),
            AssetIcon::ListTree,
            site_tree_active,
            RightPanel::SiteTree,
            StatusBarMenuTarget::Navigation,
            self.dock_side,
            root_weak.clone(),
        );
        let outline_toggle = panel_toggle(
            "outline-toggle",
            translate(language, Key::WorkspaceOutlineTitle).into(),
            AssetIcon::FileText,
            outline_active,
            RightPanel::Outline,
            StatusBarMenuTarget::Outline,
            self.dock_side,
            root_weak.clone(),
        );
        let mut left_items: Vec<AnyElement> = Vec::new();
        let mut right_items: Vec<AnyElement> = Vec::new();
        let mut left_agent_items: Vec<AnyElement> = Vec::new();
        let mut right_agent_items: Vec<AnyElement> = Vec::new();
        if self.agent_panel_side == crate::preferences::PanelSide::Left {
            if let Some(item) =
                history_toggle.filter(|_| self.display_preferences.status_bar_history_button)
            {
                left_agent_items.push(item);
            }
            if let Some(item) = agent_toggle.filter(|_| self.display_preferences.agent_panel_button)
            {
                left_agent_items.push(item);
            }
        } else {
            if let Some(item) = agent_toggle.filter(|_| self.display_preferences.agent_panel_button)
            {
                right_agent_items.push(item);
            }
            if let Some(item) =
                history_toggle.filter(|_| self.display_preferences.status_bar_history_button)
            {
                right_agent_items.push(item);
            }
        }
        let mut left_dock_items: Vec<AnyElement> = Vec::new();
        let mut right_dock_items: Vec<AnyElement> = Vec::new();
        if self.dock_side == crate::preferences::PanelSide::Left {
            if self.display_preferences.dock_navigation_button {
                left_dock_items.push(site_tree_toggle);
            }
            if self.display_preferences.dock_outline_button {
                left_dock_items.push(outline_toggle);
            }
        } else {
            if self.display_preferences.dock_navigation_button {
                right_dock_items.push(site_tree_toggle);
            }
            if self.display_preferences.dock_outline_button {
                right_dock_items.push(outline_toggle);
            }
        }
        left_items.extend(left_agent_items);
        left_items.extend(left_dock_items);
        right_items.extend(right_dock_items);
        right_items.extend(right_agent_items);
        div()
            .id("status-bar")
            .role(Role::Toolbar)
            .aria_label("Status bar")
            .tab_group()
            .child(
                StatusBar::new()
                    .left(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .min_w_0()
                            .overflow_x_hidden()
                            .children(left_items),
                    )
                    .right(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .overflow_x_hidden()
                            .children(right_items)
                            .child({
                                let themes = theme::available_themes(cx);
                                let selected_name = self.theme_name.clone();
                                let select_root = cx.entity().downgrade();
                                icon_button(
                                    "theme-menu-toggle",
                                    AssetIcon::Palette,
                                    false,
                                    "主题".into(),
                                    "主题".into(),
                                )
                                .dropdown_menu_with_anchor(
                                    Anchor::BottomRight,
                                    move |menu, _window, _cx| {
                                        let mut menu = menu.scrollable(true).max_h(px(420.0));
                                        for (name, _mode) in themes.clone() {
                                            let root = select_root.clone();
                                            let selected = name == selected_name;
                                            let label = name.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(name)
                                                    .checked(selected)
                                                    .on_click(move |_, _, cx| {
                                                        let _ = root.update(cx, |this, cx| {
                                                            this.select_theme(label.clone(), cx);
                                                        });
                                                    }),
                                            );
                                        }
                                        menu
                                    },
                                )
                            })
                            .child(
                                icon_button(
                                    "language-toggle",
                                    language_icon,
                                    false,
                                    language_label.into(),
                                    format!("{language_tooltip} · {language_label}").into(),
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.toggle_language();
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .bg(palette.frame)
                    .border_t_1()
                    .border_color(palette.line)
                    .w_full(),
            )
            .into_any_element()
    }
}

fn initial_route(
    registry: &RouteRegistry,
    start_path: Option<&str>,
    last_slug: Option<&str>,
) -> Option<RouteMatch> {
    if let Some(path) = start_path {
        if let crate::routing::RouteSelection::Match(route_match) = registry.select(path) {
            return Some(route_match);
        }
    }
    if let Ok(path) = std::env::var("CGC_START_PATH") {
        if let crate::routing::RouteSelection::Match(route_match) = registry.select(&path) {
            return Some(route_match);
        }
    }
    if let Ok(route_id) = std::env::var("CGC_START_ROUTE") {
        if let Some(route) = registry.find(&route_id) {
            return Some(RouteMatch {
                route,
                params: std::collections::BTreeMap::new(),
                query: std::collections::BTreeMap::new(),
            });
        }
    }
    let start = crate::routing::home_target(last_slug);
    if let crate::routing::RouteSelection::Match(route_match) = registry.select(&start) {
        return Some(route_match);
    }
    registry.routes().first().copied().map(|route| RouteMatch {
        route,
        params: std::collections::BTreeMap::new(),
        query: std::collections::BTreeMap::new(),
    })
}

fn build_courses_service() -> CourseCatalogService {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    let api: Arc<dyn CoursesApi> = if use_http {
        Arc::new(HttpCoursesApi::from_env())
    } else {
        Arc::new(FakeCoursesApi::with_seed(15))
    };
    CourseCatalogService::new(api)
}

fn build_notes_service() -> CourseNotesService {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    let api: Arc<dyn NotesApi> = if use_http {
        Arc::new(HttpNotesApi::from_env())
    } else {
        Arc::new(FakeNotesApi::default())
    };
    CourseNotesService::new(api)
}

fn status_label(language: Language, status: &str) -> &'static str {
    translate(
        language,
        match status {
            "open" => Key::EventsStatusOpen,
            "closed" => Key::EventsStatusClosed,
            "cancelled" => Key::EventsStatusCancelled,
            _ => Key::EventsStatusDraft,
        },
    )
}

fn course_row(
    course: &CourseSummary,
    origin: Option<AnyElement>,
    language: Language,
    palette: &theme::Palette,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let starts = course
        .starts_at
        .as_deref()
        .map(|value| value.chars().take(10).collect::<String>())
        .unwrap_or_default();
    let price = if course.pricing_enabled {
        translate(language, Key::EventsListPaid)
    } else {
        translate(language, Key::EventsListFree)
    };
    let course_id = course.id.clone();
    div()
        .id(format!("course-row-{}", course.id))
        .test_support()
        .role(Role::Link)
        .aria_label(course.title.clone())
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(space(2))
        .px(space(2))
        .py(space(1))
        .border_b_1()
        .border_color(palette.line)
        .hover(|style| style.bg(palette.soft))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_color(palette.ink).child(course.title.clone()))
                .children(origin)
                .child(div().text_size(px(11.0)).text_color(palette.ink_3).child({
                    let base = format!("{starts} · {price}");
                    match course.registration_deadline.as_deref() {
                        Some(deadline) => {
                            let deadline = deadline.chars().take(10).collect::<String>();
                            format!(
                                "{base} · {} {deadline}",
                                translate(language, Key::EventsListDeadline)
                            )
                        }
                        None => base,
                    }
                })),
        )
        .child({
            // 仅 open 状态采用派生 enrollment_badge；非 open（closed/cancelled/draft）
            // 优先显示条目状态词，避免「已结束但清空截止时间」在列表误标「报名中」。
            let badge_key = (course.status == "open")
                .then(|| {
                    course
                        .enrollment_badge
                        .as_deref()
                        .and_then(crate::root_view::nav_copy::enrollment_badge_key)
                })
                .flatten();
            let label = match badge_key {
                Some(key) => translate(language, key),
                None => status_label(language, course.status.as_str()),
            };
            div()
                .id(format!("course-badge-{}", course.id))
                .test_support()
                .aria_label(label.to_string())
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(RADIUS_SMALL))
                .bg(palette.soft)
                .text_size(px(11.0))
                .text_color(palette.ink_2)
                .child(label)
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.navigate_to_course_detail(&course_id, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// 二维码剩余秒数；服务端少了 expiresAt 时按 10 分钟兜底（与后端有效期一致）。
fn remaining_seconds(expires_at: Option<&str>) -> i64 {
    expires_at
        .and_then(parse_rfc3339_epoch)
        .map(|deadline| (deadline - now_epoch_seconds()).max(0))
        .unwrap_or(600)
}

fn build_learning_host_api(scope: &LeaseScope) -> Arc<dyn LearningHostApi> {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    if use_http {
        Arc::new(HttpLearningHostApi::new(
            cgc_platform::api::GraphqlClient::new(&scope.endpoint),
        ))
    } else {
        Arc::new(FakeLearningHostApi::default())
    }
}

fn build_learning_host_vault(scope: &LeaseScope) -> Arc<dyn SecretVault> {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    if use_http {
        Arc::new(KeychainVault::for_scope(scope))
    } else {
        Arc::new(MemoryVault::default())
    }
}

fn build_enrollments_api() -> Arc<dyn EnrollmentsApi> {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    if use_http {
        Arc::new(HttpEnrollmentsApi::from_env())
    } else {
        Arc::new(FakeEnrollmentsApi)
    }
}

fn build_orders_api() -> Arc<dyn OrdersApi> {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    if use_http {
        Arc::new(cgc_events::orders::HttpOrdersApi::from_env())
    } else {
        Arc::new(cgc_events::orders::FakeOrdersApi::demo())
    }
}

fn build_workspace_service() -> WorkspaceService {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    let api: Arc<dyn WorkspaceApi> = if use_http {
        Arc::new(HttpWorkspaceApi::from_env())
    } else if std::env::var("CGC_WORKSPACE_EMPTY").as_deref() == Ok("1") {
        Arc::new(FakeWorkspaceApi::empty())
    } else {
        Arc::new(FakeWorkspaceApi::demo())
    };
    WorkspaceService::new(api)
}

fn workspace_role_label(language: Language, role: &str) -> &'static str {
    translate(
        language,
        match role {
            "owner" => Key::AppWorkspaceRoleOwner,
            "admin" => Key::AppWorkspaceRoleAdmin,
            "tutor" => Key::AppWorkspaceRoleTutor,
            "volunteer" => Key::AppWorkspaceRoleVolunteer,
            _ => Key::AppWorkspaceRoleLearner,
        },
    )
}

fn build_events_service() -> EventListService {
    let use_http = !cgc_platform::runtime::use_fake_backend();
    let api: Arc<dyn EventsApi> = if use_http {
        Arc::new(HttpEventsApi::from_env())
    } else {
        Arc::new(FakeEventsApi::with_seed(23))
    };
    EventListService::new(api)
}

fn event_status_tag(status: &str, label: gpui_kit::SharedString) -> Tag {
    let tag = match status {
        "cancelled" => Tag::danger(),
        "ended" => Tag::secondary(),
        "published" | "confirmed" => Tag::success(),
        _ => Tag::secondary(),
    };
    tag.child(label)
}

fn status_key(status: &str) -> Key {
    match status {
        "open" => Key::EventsStatusOpen,
        "closed" => Key::EventsStatusClosed,
        "cancelled" => Key::EventsStatusCancelled,
        _ => Key::EventsStatusDraft,
    }
}

fn filter_key(filter: StatusFilter) -> Key {
    match filter {
        StatusFilter::All => Key::EventsFilterAll,
        StatusFilter::Open => Key::EventsFilterOpen,
        StatusFilter::Closed => Key::EventsFilterClosed,
        StatusFilter::Cancelled => Key::EventsFilterCancelled,
    }
}

fn version_at_least_24(version: &str) -> bool {
    version
        .split('.')
        .next()
        .and_then(|major| major.parse::<u64>().ok())
        .is_some_and(|major| major >= 24)
}

fn terminal_status_label(language: Language, status: &str) -> &'static str {
    translate(
        language,
        match status {
            "expired" => Key::EventsPayTerminalExpired,
            "cancelled" => Key::EventsPayTerminalCancelled,
            "refunded" => Key::EventsPayTerminalRefunded,
            "forfeited" => Key::EventsPayTerminalForfeited,
            "refunding" => Key::EventsPayTerminalRefunding,
            "refund_failed" => Key::EventsPayTerminalRefundFailed,
            _ => Key::EventsPayFailed,
        },
    )
}

fn payment_remaining_secs(expire_at: &str) -> Option<u64> {
    let expires = parse_rfc3339_epoch(expire_at)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    u64::try_from(expires - now).ok()
}

fn enroll_status_label(language: Language, status: &str) -> &'static str {
    translate(
        language,
        match status {
            "confirmed" => Key::EventsEnrollStatusConfirmed,
            "pending" => Key::EventsEnrollStatusPending,
            "payment_pending" => Key::EventsEnrollStatusPaymentPending,
            "cancelled" => Key::EventsEnrollStatusCancelled,
            "rejected" => Key::EventsEnrollStatusRejected,
            "expired" => Key::EventsEnrollStatusExpired,
            _ => Key::EventsEnrollStatusPending,
        },
    )
}

fn enroll_error_label(language: Language, suffix: &str) -> &'static str {
    translate(
        language,
        match suffix {
            "duplicate" => Key::EventsEnrollErrorDuplicate,
            "not_open" => Key::EventsEnrollErrorNotOpen,
            "full" => Key::EventsEnrollErrorFull,
            "invite_required" => Key::EventsEnrollErrorInviteRequired,
            "tier_required" => Key::EventsEnrollErrorTierRequired,
            "tier_unavailable" => Key::EventsEnrollErrorTierUnavailable,
            "age_required" => Key::EventsEnrollErrorAgeRequired,
            "auth" => Key::EventsEnrollErrorAuth,
            _ => Key::EventsEnrollErrorGeneric,
        },
    )
}

pub fn main_window_options() -> WindowOptions {
    // 透明 titlebar + 自绘 header：红绿灯位置由 gpui 负责，拖动/双击由
    // `TitleBar` 组件自己处理（`app_owns_titlebar_drag` 也由它设置）。
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            traffic_light_position: Some(point(px(TRAFFIC_LIGHT_X), px(TRAFFIC_LIGHT_Y))),
            ..TitleBar::title_bar_options()
        }),
        window_decorations: Some(WindowDecorations::Client),
        window_min_size: Some(Size {
            width: px(800.0),
            height: px(560.0),
        }),
        ..TitleBar::window_options()
    }
}

fn nav_icon(icon: NavIcon) -> AssetIcon {
    match icon {
        NavIcon::Home => AssetIcon::House,
        NavIcon::Workspace => AssetIcon::LayoutDashboard,
        NavIcon::Events => AssetIcon::CalendarDays,
        NavIcon::Courses => AssetIcon::BookOpen,
        NavIcon::Companion => AssetIcon::BotMessageSquare,
    }
}

/// 状态栏按钮右键菜单的目标（决定 Dock 切换作用于哪个面板）。
#[derive(Clone, Copy)]
enum StatusBarMenuTarget {
    Agent,
    Navigation,
    Outline,
}

fn render_hide_button_menu(
    menu: PopupMenu,
    language: Language,
    button: state::StatusBarButton,
    root: WeakEntity<RootView>,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(translate(language, Key::AppSettingsHideButton)).on_click(
            move |_, _, cx| {
                let _ = root.update(cx, |root, cx| {
                    root.hide_status_bar_button(button, cx);
                });
            },
        ),
    )
}

fn render_panel_status_bar_menu(
    menu: PopupMenu,
    language: Language,
    target: StatusBarMenuTarget,
    side: crate::preferences::PanelSide,
    root: WeakEntity<RootView>,
) -> PopupMenu {
    use crate::preferences::PanelSide;
    let button = match target {
        StatusBarMenuTarget::Agent => state::StatusBarButton::Agent,
        StatusBarMenuTarget::Navigation => state::StatusBarButton::Navigation,
        StatusBarMenuTarget::Outline => state::StatusBarButton::Outline,
    };
    let left_root = root.clone();
    let right_root = root.clone();
    let menu = menu
        .item(
            PopupMenuItem::new(translate(language, Key::AppSettingsDockLeft))
                .checked(side == PanelSide::Left)
                .on_click(move |_, _, cx| {
                    let _ = left_root.update(cx, |root, cx| match target {
                        StatusBarMenuTarget::Agent => {
                            root.set_agent_panel_side(PanelSide::Left, cx)
                        }
                        _ => root.set_dock_side(PanelSide::Left, cx),
                    });
                }),
        )
        .item(
            PopupMenuItem::new(translate(language, Key::AppSettingsDockRight))
                .checked(side == PanelSide::Right)
                .on_click(move |_, _, cx| {
                    let _ = right_root.update(cx, |root, cx| match target {
                        StatusBarMenuTarget::Agent => {
                            root.set_agent_panel_side(PanelSide::Right, cx)
                        }
                        _ => root.set_dock_side(PanelSide::Right, cx),
                    });
                }),
        )
        .separator();
    render_hide_button_menu(menu, language, button, root)
}

fn render_panel_resize_handle(
    side: ResizeSide,
    panel_side: crate::preferences::PanelSide,
    palette: &theme::Palette,
    header_bridge: bool,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let root = cx.entity().downgrade();
    let id = match side {
        ResizeSide::Left => "agent-panel-resize-handle",
        ResizeSide::Right => "right-dock-resize-handle",
    };
    div()
        .id(id)
        .relative()
        .w(px(5.0))
        .flex_none()
        .h_full()
        .cursor_col_resize()
        .group(id)
        // Keep the 5 px drag target while painting only a 1 px separator.
        // 上下各溢出 1px，压住 titlebar / footer 的边线，避免 T 字口留白。
        .child(
            div()
                .absolute()
                .top(px(-1.0))
                .bottom(px(-1.0))
                .left(px(2.0))
                .w(px(1.0))
                .bg(palette.line)
                .group_hover(id, |style| style.bg(palette.accent)),
        )
        // 横线只画在两侧都有 header 的交接处，补上 resize gutter 吃掉的那 5px。
        .children(header_bridge.then(|| {
            div()
                .absolute()
                .top(px(COLUMN_HEADER_HEIGHT - 1.0))
                .left_0()
                .w_full()
                .h(px(1.0))
                .bg(palette.line)
                .group_hover(id, |style| style.bg(palette.accent))
        }))
        .on_drag(side, move |_, position, _, cx| {
            let _ = root.update(cx, |this, cx| {
                let width = match side {
                    ResizeSide::Left => this.agent_panel_width,
                    ResizeSide::Right => this.right_panel_width,
                };
                // on_drag 的 position 是元素内偏移，不是窗口坐标；这里只记录
                // 起始宽度，第一次 drag_move 时再用真实的窗口坐标初始化。
                let _ = position;
                this.resize_drag = Some((side, f32::NAN, width));
                cx.notify();
            });
            cx.new(|_| ResizeGhost)
        })
        .on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<ResizeSide>, window, cx| {
                let Some((drag_side, start_x, start_width)) = this.resize_drag else {
                    return;
                };
                if drag_side != side {
                    return;
                }
                let current = event.event.position.x.as_f32();
                if !start_x.is_finite() {
                    this.resize_drag = Some((drag_side, current, start_width));
                    return;
                }
                let delta = match panel_side {
                    crate::preferences::PanelSide::Left => current - start_x,
                    crate::preferences::PanelSide::Right => start_x - current,
                };
                let viewport = window.viewport_size().width.as_f32();
                let other = match side {
                    ResizeSide::Left => this.right_panel_width,
                    ResizeSide::Right => this.agent_panel_width,
                };
                let max = (viewport - other - 320.0).max(260.0);
                let agent_min = *crate::preferences::AGENT_PANEL_WIDTH_RANGE.start() as f32;
                let dock_min = *crate::preferences::DOCK_WIDTH_RANGE.start() as f32;
                match side {
                    ResizeSide::Left => {
                        this.agent_panel_width = (start_width + delta).clamp(agent_min, max)
                    }
                    ResizeSide::Right => {
                        this.right_panel_width = (start_width + delta).clamp(dock_min, max)
                    }
                }
                this.workspace_layout_overridden = true;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(250))
                        .await;
                    let _ = this.update(cx, |this, cx| this.persist_workspace_layout(cx));
                })
                .detach();
                cx.notify();
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.resize_drag = None;
                this.persist_workspace_layout(cx);
            }),
        )
        .into_any_element()
}

fn render_loading_state(language: Language, key: Key, palette: &theme::Palette) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .text_size(px(12.0))
        .text_color(palette.ink_3)
        .child(Spinner::new())
        .child(translate(language, key))
        .into_any_element()
}

fn upgrade_overlay_title_key(notice: &cgc_platform::api::UpgradeNotice) -> Key {
    if notice.is_kill_switch() {
        Key::PlatformUpgradeDisabledTitle
    } else if notice.is_blocked() {
        Key::PlatformUpgradeBlockedTitle
    } else {
        Key::PlatformUpgradeTitle
    }
}

fn upgrade_overlay_message(
    notice: &cgc_platform::api::UpgradeNotice,
    language: Language,
) -> String {
    let trimmed = notice.message.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    translate(
        language,
        if notice.is_kill_switch() {
            Key::PlatformUpgradeDisabledMessage
        } else {
            Key::PlatformUpgradeDefaultMessage
        },
    )
    .to_string()
}

impl RootView {
    fn render_upgrade_overlay(
        &mut self,
        notice: &cgc_platform::api::UpgradeNotice,
        language: Language,
        palette: &theme::Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use gpui_kit::component::button::ButtonVariants as _;
        let overlay_focus = self.ensure_upgrade_overlay_focus(cx);
        if !overlay_focus.is_focused(window) {
            window.focus(&overlay_focus, cx);
        }
        let title = translate(language, upgrade_overlay_title_key(notice));
        let message = upgrade_overlay_message(notice, language);
        let current_line = format!(
            "{}: {}",
            translate(language, Key::PlatformUpgradeCurrentVersion),
            cgc_platform::runtime::client_version()
        );
        let min_line = notice.min_version.as_deref().map(|version| {
            format!(
                "{}: {version}",
                translate(language, Key::PlatformUpgradeMinVersion)
            )
        });
        let download_url = notice.safe_download_url();
        let retry_root = cx.entity().downgrade();

        div()
            .id("upgrade-gate-overlay")
            .test_support()
            .track_focus(&overlay_focus)
            .on_key_down(|_, _, cx| {
                cx.stop_propagation();
            })
            .absolute()
            .top(px(TITLEBAR_HEIGHT))
            .left_0()
            .right_0()
            .bottom_0()
            .bg(Hsla {
                h: 0.0,
                s: 0.0,
                l: 0.0,
                a: 0.52,
            })
            .flex()
            .items_center()
            .justify_center()
            .px(px(24.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .child(
                div()
                    .id("upgrade-gate-card")
                    .test_support()
                    .w(px(440.0))
                    .max_w_full()
                    .p(px(24.0))
                    .rounded(px(RADIUS_MEDIUM))
                    .border_1()
                    .border_color(palette.line)
                    .bg(palette.card)
                    .shadow_sm()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(palette.ink_3)
                            .child(message),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .p(px(10.0))
                            .rounded(px(RADIUS_SMALL))
                            .bg(palette.canvas)
                            .border_1()
                            .border_color(palette.line)
                            .text_size(px(12.0))
                            .text_color(palette.ink_3)
                            .child(current_line)
                            .children(min_line),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_end()
                            .gap(px(8.0))
                            .child(
                                Button::new("upgrade-gate-retry")
                                    .ghost()
                                    .label(translate(language, Key::PlatformUpgradeRetry))
                                    .on_click(move |_, _, cx| {
                                        let _ = retry_root
                                            .update(cx, |this, cx| this.retry_upgrade_gate(cx));
                                    }),
                            )
                            .child(
                                Button::new("upgrade-gate-download")
                                    .primary()
                                    .label(translate(language, Key::PlatformUpgradeDownload))
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&download_url);
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn shortcut_kbd(stroke: &'static str) -> Kbd {
    Kbd::new(gpui_kit::Keystroke::parse(stroke).expect("valid shortcut"))
}

#[cfg(test)]
pub(crate) fn upgrade_latch_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{
        fuzzy_score, slash_candidates, slash_query, CommandView, LoginError, LoginMode, RootView,
        WechatLoginView,
    };
    use crate::i18n::{translate, Key, Language};
    use crate::registration::build_registry;
    use crate::root_view::controller::terminal_cwd;
    use crate::theme::ThemePreference;
    use cgc_agent_ui::conversation::{ConversationThread, Entry as ConversationEntry};
    use cgc_platform::session::{
        AuthError, FakeAuthApi, MemoryStore, SessionService, SignedInSession,
    };
    use std::path::Path;

    #[test]
    fn title_edit_target_locks_the_started_panel() {
        use super::screens::AgentPanelContent;
        use super::state::TitleEditTarget;
        use super::title_edit_target_for;

        assert_eq!(
            title_edit_target_for(AgentPanelContent::Terminal, Some("a")),
            Some(TitleEditTarget::Terminal("a".to_string()))
        );
        assert_eq!(
            title_edit_target_for(AgentPanelContent::Terminal, None),
            None,
            "没有 active 实例时不锁定目标"
        );
        assert_eq!(
            title_edit_target_for(AgentPanelContent::Native, Some("a")),
            Some(TitleEditTarget::Native),
            "切换实例也不改变目标种类"
        );
        assert_eq!(
            title_edit_target_for(AgentPanelContent::External, None),
            Some(TitleEditTarget::External)
        );
    }

    fn fake_signed_in() -> SignedInSession {
        SignedInSession {
            token: "fake-desktop-token".to_string(),
            user_id: "u-1".to_string(),
            email: Some("demo@example.com".to_string()),
            is_platform_admin: false,
        }
    }

    thread_local! {
        /// R16：导航与布局用例会经 `navigate` → `persist_workspace_state` 把工作区状态
        /// 整文件重写。夹具在用例线程首次构造视图时安装隔离 guard，把
        /// `CGC_WORKSPACE_STATE_FILE` 指向用例私有的临时文件，避免写进开发者真实状态文件。
        /// guard 自带进程级锁，因此不依赖测试线程数（CI 的 `cargo test --workspace` 是并行的）。
        static WORKSPACE_STATE_ISOLATION: std::cell::RefCell<Option<WorkspaceStateIsolation>> =
            const { std::cell::RefCell::new(None) };
    }

    /// 用例私有的工作区状态文件；`Drop` 时还原进程级 env 并删除临时文件。
    ///
    /// guard 在整个生命周期里持有进程级环境锁（`workspace_state::test_env_lock`，与
    /// `workspace_state` 自身用例共用）：`CGC_WORKSPACE_STATE_FILE` 是进程级 env，而 CI
    /// 的 workspace 步骤是裸 `cargo test --workspace`（并行），靠 `--test-threads=1`
    /// 串行才成立的前提在 CI 上不成立。
    pub(super) struct WorkspaceStateIsolation {
        previous: Option<std::ffi::OsString>,
        file: std::path::PathBuf,
        /// 持锁到 guard drop；同线程嵌套申请时是空壳（锁由外层 guard 持有）。
        _env_lock: crate::workspace_state::test_env_lock::Guard,
    }

    impl WorkspaceStateIsolation {
        fn install(file: std::path::PathBuf) -> Self {
            let env_lock = crate::workspace_state::test_env_lock::acquire();
            let previous = std::env::var_os("CGC_WORKSPACE_STATE_FILE");
            std::env::set_var("CGC_WORKSPACE_STATE_FILE", &file);
            Self {
                previous,
                file,
                _env_lock: env_lock,
            }
        }
    }

    impl Drop for WorkspaceStateIsolation {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(previous) => std::env::set_var("CGC_WORKSPACE_STATE_FILE", previous),
                None => std::env::remove_var("CGC_WORKSPACE_STATE_FILE"),
            }
            let _ = std::fs::remove_file(&self.file);
        }
    }

    /// 隔离状态文件路径：临时目录下按进程隔离，每次调用换一个新文件名，
    /// 避免用例之间共享残留状态。
    fn isolated_workspace_state_file() -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let index = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory =
            std::env::temp_dir().join(format!("cgc-root-view-state-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("isolated workspace state directory");
        directory.join(format!("workspace_state-{index}.json"))
    }

    /// 默认状态文件的摘要：断言只比较摘要，失败时不把开发者状态文件内容打进测试输出。
    pub(super) fn default_state_digest(path: &std::path::Path) -> Option<String> {
        std::fs::read(path)
            .ok()
            .map(|bytes| cgc_platform::registry::checksum::sha256_hex(&bytes))
    }

    /// 供同 crate 其他测试模块复用同一套隔离（`enrollment_tests` 点跨台入口也会
    /// 整文件持久化工作区状态）。调用方持有 guard 到用例结束：`Drop` 还原
    /// `CGC_WORKSPACE_STATE_FILE` 并清理临时文件。
    pub(super) fn isolate_workspace_state() -> WorkspaceStateIsolation {
        WorkspaceStateIsolation::install(isolated_workspace_state_file())
    }

    fn view() -> RootView {
        WORKSPACE_STATE_ISOLATION.with(|isolation| {
            // 同一用例可能构造多个 view：保留首个 guard，否则第二个空壳 guard 会在
            // 替换 `Some` 时释放真正的进程锁，等于测试环境隔离失效（P2-2 边角）。
            if isolation.borrow().is_none() {
                *isolation.borrow_mut() = Some(isolate_workspace_state());
            }
        });
        let session = SessionService::new(
            Box::new(FakeAuthApi::demo()),
            Box::new(MemoryStore::default()),
        );
        RootView::with_session_from(
            build_registry().expect("registry builds"),
            Language::Zh,
            ThemePreference::System,
            session,
            "/learning",
        )
    }

    fn activate_context_tab(view: &mut RootView, path: &str, title: &str) {
        let tab = super::state::PaneTab::page(path, title);
        view.state.active_tab = Some(tab.id.clone());
        view.state.tabs.push(tab);
        view.navigate(path);
    }

    #[test]
    fn reset_workspace_layout_keeps_navigation_and_restores_panel_defaults() {
        use super::state::{PanelMemory, RightPanel};

        let mut view = view();
        view.agent_panel_open = false;
        view.right_panel_open = false;
        view.right_panel = RightPanel::Outline;
        view.panel_memory = PanelMemory {
            panel: RightPanel::Outline,
            open: false,
        };
        view.agent_panel_width = 500.0;
        view.right_panel_width = 400.0;
        view.site_tree_courses_open = true;
        view.site_tree_query = "hitl".to_string();
        activate_context_tab(&mut view, "/courses", "课程");

        let preferences = crate::preferences::Preferences {
            agent_panel_width: 420.0,
            dock_width: 300.0,
            agent_panel_side: crate::preferences::PanelSide::Right,
            dock_side: crate::preferences::PanelSide::Left,
            dock_starts_open: false,
            ..Default::default()
        };
        view.apply_panel_defaults(&preferences);

        // 导航记忆保留：标签、active tab、站点树展开与搜索。
        assert_eq!(view.tabs.len(), 1);
        assert_eq!(view.active_tab.as_deref(), Some("page:/courses"));
        assert!(view.site_tree_courses_open);
        assert_eq!(view.site_tree_query, "hitl");
        // 布局回到 Panels 默认值。
        assert_eq!(view.agent_panel_width, 420.0);
        assert_eq!(view.right_panel_width, 300.0);
        assert!(view.agent_panel_open);
        assert!(!view.right_panel_open);
        assert_eq!(view.right_panel, RightPanel::SiteTree);
        assert_eq!(view.panel_memory.panel, RightPanel::SiteTree);
        assert!(!view.panel_memory.open);
        assert_eq!(view.agent_panel_side, crate::preferences::PanelSide::Right);
        assert_eq!(view.dock_side, crate::preferences::PanelSide::Left);
    }

    fn context_prompt(view: &RootView, agent: &str) -> String {
        let token = crate::composer_context::auto_page_token();
        let input = gpui_kit::component::input::InputContent::new(format!(
            "{}what is on this page?",
            token.text()
        ))
        .with_token(0..token.text().len(), token)
        .unwrap();
        crate::composer_context::ComposerContext::default()
            .freeze(
                &input,
                view.page_context.visible(),
                std::path::Path::new("."),
                &view.page_context,
                crate::page_context::ConversationScope::new("projection-review-test", agent),
            )
            .1
    }

    fn context_event(id: &str, title: &str) -> cgc_events::detail::EventDetail {
        let mut detail =
            cgc_events::detail::EventDetail::from_summary(&cgc_events::list::EventSummary {
                id: id.into(),
                title: title.into(),
                status: "open".into(),
                visibility: "public".into(),
                enrollment_policy: "open".into(),
                capacity: None,
                confirmed_count: None,
                enrollment_badge: None,
                registration_deadline: None,
                starts_at: None,
                venue: None,
                pricing_enabled: false,
            });
        detail.description = Some(format!("Description for {title}"));
        detail
    }

    #[test]
    fn event_context_never_attributes_cached_or_unready_details_to_the_active_event() {
        use crate::page_context::PageBody;
        let mut view = view();
        activate_context_tab(&mut view, "/w/2046/events/event-a", "Event A");
        view.state.detail.begin_load("event-a");
        view.state.detail.adopt(context_event("event-a", "Event A"));
        view.refresh_page_context();
        for agent in ["native", "codex"] {
            assert!(context_prompt(&view, agent).contains("Description for Event A"));
        }
        activate_context_tab(&mut view, "/w/2046/events/event-b", "Event B");
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Loading);
        for agent in ["native", "codex"] {
            let prompt = context_prompt(&view, agent);
            assert!(prompt.contains("route=/w/2046/events/event-b"));
            assert!(!prompt.contains("Description for Event A"));
        }
        view.state.detail.begin_load("event-b");
        assert_eq!(view.state.detail.detail().unwrap().id, "event-a");
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Loading);
        view.state
            .detail
            .fail(&cgc_events::list::EventsError::Transport(
                "Event B request failed".into(),
            ));
        view.refresh_page_context();
        assert!(
            matches!(view.page_context.visible().unwrap().body, PageBody::Unavailable(ref reason) if reason.contains("Event B request failed"))
        );
        for agent in ["native", "codex"] {
            assert!(!context_prompt(&view, agent).contains("Description for Event A"));
        }
        view.state.detail.adopt(context_event("event-a", "Event A"));
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Loading);
        view.state.detail.adopt(context_event("event-b", "Event B"));
        view.refresh_page_context();
        for agent in ["native", "codex"] {
            let prompt = context_prompt(&view, agent);
            assert!(prompt.contains("Description for Event B"));
            assert!(!prompt.contains("Description for Event A"));
        }
        view.state.detail.begin_load("event-b");
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Loading);
        for agent in ["native", "codex"] {
            assert!(!context_prompt(&view, agent).contains("Description for Event B"));
        }
        view.state
            .detail
            .fail(&cgc_events::list::EventsError::Transport(
                "Previous event request failed".into(),
            ));
        activate_context_tab(&mut view, "/w/2046/events/event-c", "Event C");
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Loading);
        for agent in ["native", "codex"] {
            let prompt = context_prompt(&view, agent);
            assert!(prompt.contains("route=/w/2046/events/event-c"));
            assert!(!prompt.contains("Previous event request failed"));
        }
    }

    #[test]
    fn learning_context_filters_event_enrollments_while_participation_pages_keep_them() {
        use crate::page_context::PageBody;
        let mut view = view();
        let event = cgc_events::enrollments::MyEnrollmentRow {
            id: "event-enrollment".into(),
            workspace_id: "ws-1".into(),
            status: "confirmed".into(),
            target_title: Some("Event registration outside the learning list".into()),
            starts_at: None,
            event_id: Some("event-a".into()),
            course_id: None,
            payment_mode: None,
            check_in_code: None,
        };
        let course = cgc_events::enrollments::MyEnrollmentRow {
            id: "course-enrollment".into(),
            target_title: Some("Visible learning course".into()),
            event_id: None,
            course_id: Some("course-a".into()),
            ..event.clone()
        };
        view.state.enrollments_rows = vec![event.clone(), course];
        view.state.enrollments_state = super::EnrollmentsListState::Ready;
        activate_context_tab(&mut view, "/learning", "My learning");
        view.refresh_page_context();
        for agent in ["native", "codex"] {
            let prompt = context_prompt(&view, agent);
            assert!(prompt.contains("Visible learning course"));
            assert!(!prompt.contains("Event registration outside the learning list"));
        }
        let course_only_version = view.page_context.visible().unwrap().version;
        view.state.enrollments_rows[0].target_title =
            Some("Updated hidden event registration".into());
        view.refresh_page_context();
        assert_eq!(
            view.page_context.visible().unwrap().version,
            course_only_version
        );
        view.state.enrollments_rows = vec![event];
        view.refresh_page_context();
        assert_eq!(view.page_context.visible().unwrap().body, PageBody::Empty);
        for agent in ["native", "codex"] {
            assert!(!context_prompt(&view, agent)
                .contains("Event registration outside the learning list"));
        }
        for path in ["/participations"] {
            activate_context_tab(&mut view, path, "Participations");
            view.refresh_page_context();
            for agent in ["native", "codex"] {
                assert!(context_prompt(&view, agent)
                    .contains("Event registration outside the learning list"));
            }
        }
    }

    #[test]
    fn course_context_includes_visible_objective_instructions_and_versions_changes() {
        use cgc_courses::content::{
            CourseContent, CourseContentDocument, CourseIssue, CourseObjective,
        };

        let mut view = view();
        let mut content = CourseContent {
            course_id: "course-a".into(),
            title: "Course A".into(),
            description: None,
            revision_number: Some(1),
            published_at: None,
            document: CourseContentDocument {
                goals: vec!["Learn ownership".into()],
                issues: vec![CourseIssue {
                    id: Some("issue-a".into()),
                    title: Some("Ownership".into()),
                    objectives: vec![
                        CourseObjective {
                            id: Some("objective-required".into()),
                            title: Some("Practice borrowing".into()),
                            required: true,
                            prereq_ids: Vec::new(),
                            activity: Some("Borrow a value without moving it".into()),
                            assessment: None,
                            rubric: Vec::new(),
                            materials: Vec::new(),
                            agent_actions: Vec::new(),
                        },
                        CourseObjective {
                            id: Some("objective-optional".into()),
                            title: None,
                            required: false,
                            prereq_ids: Vec::new(),
                            activity: None,
                            assessment: None,
                            rubric: Vec::new(),
                            materials: Vec::new(),
                            agent_actions: Vec::new(),
                        },
                    ],
                    ..Default::default()
                }],
                ..Default::default()
            },
        };
        for focused_issue in [false, true] {
            activate_context_tab(&mut view, "/w/2046/courses/course-a/learn", "Course A");
            if focused_issue {
                activate_context_tab(
                    &mut view,
                    "/w/2046/courses/course-a/learn?issue=issue-a",
                    "Ownership",
                );
            }
            view.state.content.begin_load("course-a");
            view.state.content.adopt(content.clone());
            view.refresh_page_context();
            let original_version = view.page_context.visible().unwrap().version;
            for agent in ["native", "codex"] {
                let prompt = context_prompt(&view, agent);
                assert!(prompt
                    .contains("Practice borrowing · required · Borrow a value without moving it"));
                assert!(prompt.contains("Objective · optional"));
            }

            content.document.issues[0].objectives[0].activity =
                Some("Explain when the borrow ends".into());
            view.state.content.adopt(content.clone());
            view.refresh_page_context();
            let activity_version = view.page_context.visible().unwrap().version;
            assert_ne!(activity_version, original_version);
            for agent in ["native", "codex"] {
                let prompt = context_prompt(&view, agent);
                assert!(
                    prompt.contains("Practice borrowing · required · Explain when the borrow ends")
                );
                assert!(!prompt.contains("Borrow a value without moving it"));
            }

            content.document.issues[0].objectives[0].required = false;
            view.state.content.adopt(content.clone());
            view.refresh_page_context();
            assert_ne!(
                view.page_context.visible().unwrap().version,
                activity_version
            );
            for agent in ["native", "codex"] {
                let prompt = context_prompt(&view, agent);
                assert!(
                    prompt.contains("Practice borrowing · optional · Explain when the borrow ends")
                );
                assert!(!prompt.contains("Practice borrowing · required"));
            }
            content.document.issues[0].objectives[0].required = true;
            content.document.issues[0].objectives[0].activity =
                Some("Borrow a value without moving it".into());
        }
    }

    #[test]
    fn retained_course_content_refreshes_when_learning_revision_changes() {
        use crate::page_context::PageBody;
        use cgc_courses::catalog::CourseDetail;
        use cgc_courses::content::{CourseContent, CourseContentDocument, CourseContentState};

        for (previous_revision, refreshed_revision) in
            [(Some(1), Some(2)), (Some(1), None), (None, Some(2))]
        {
            let mut view = view();
            let detail = CourseDetail {
                id: "course-a".into(),
                title: "Course A".into(),
                description: None,
                status: "published".into(),
                visibility: "public".into(),
                workspace_id: Some("course-workspace".into()),
                pricing_enabled: false,
                enrollment_policy: "open".into(),
                enrollment_badge: None,
                available_price_tiers: Vec::new(),
                enrollment_status: Some("confirmed".into()),
                revision_number: previous_revision,
            };
            let content = CourseContent {
                course_id: "course-a".into(),
                title: "Course A".into(),
                description: None,
                revision_number: previous_revision,
                published_at: None,
                document: CourseContentDocument {
                    goals: vec!["Original revision material".into()],
                    ..CourseContentDocument::default()
                },
            };
            activate_context_tab(&mut view, "/w/2046/courses/course-a/learn", "Course A");
            view.adopt_course_detail(detail.clone());
            view.state.content.begin_load("course-a");
            view.state.content.adopt(content.clone());
            view.refresh_page_context();
            let original_version = view.page_context.visible().unwrap().version;
            for agent in ["native", "codex"] {
                assert!(context_prompt(&view, agent).contains("Original revision material"));
            }

            for revision in [previous_revision, refreshed_revision] {
                activate_context_tab(&mut view, "/w/2046", "Workspace");
                activate_context_tab(&mut view, "/w/2046/courses/course-a/learn", "Course A");
                assert!(view.state.course_detail.detail().is_none());
                assert_eq!(view.state.content.content(), Some(&content));
                view.adopt_course_detail(CourseDetail {
                    revision_number: revision,
                    ..detail.clone()
                });
                view.refresh_page_context();
                if revision == previous_revision {
                    assert_eq!(view.state.content.state(), &CourseContentState::Ready);
                    assert_eq!(view.state.content.content(), Some(&content));
                    assert_eq!(
                        view.page_context.visible().unwrap().version,
                        original_version
                    );
                    for agent in ["native", "codex"] {
                        assert!(context_prompt(&view, agent).contains("Original revision material"));
                    }
                }
            }

            assert_eq!(view.state.content.state(), &CourseContentState::Idle);
            assert!(view.state.content.content().is_none());
            let loading = view.page_context.visible().unwrap();
            assert_eq!(loading.body, PageBody::Loading);
            assert_eq!(loading.course.unwrap().revision, refreshed_revision);
            for agent in ["native", "codex"] {
                assert!(!context_prompt(&view, agent).contains("Original revision material"));
            }

            view.state.content.begin_load("course-a");
            view.state.content.adopt(CourseContent {
                revision_number: refreshed_revision,
                document: CourseContentDocument {
                    goals: vec!["Updated revision material".into()],
                    ..CourseContentDocument::default()
                },
                ..content
            });
            view.refresh_page_context();
            assert_eq!(view.state.content.state(), &CourseContentState::Ready);
            let refreshed = view.page_context.visible().unwrap();
            assert_eq!(refreshed.course.unwrap().revision, refreshed_revision);
            assert_ne!(refreshed.version, original_version);
            for agent in ["native", "codex"] {
                let prompt = context_prompt(&view, agent);
                assert!(prompt.contains("Updated revision material"));
                assert!(!prompt.contains("Original revision material"));
            }
        }
    }

    #[test]
    fn learning_home_context_excludes_unconfirmed_courses() {
        let mut view = view();
        view.state.enrollments_rows = vec![
            cgc_events::enrollments::MyEnrollmentRow {
                id: "enr-a".into(),
                workspace_id: "ws-1".into(),
                status: "confirmed".into(),
                target_title: Some("Confirmed course".into()),
                starts_at: None,
                event_id: None,
                course_id: Some("c-1".into()),
                payment_mode: None,
                check_in_code: None,
            },
            cgc_events::enrollments::MyEnrollmentRow {
                id: "enr-b".into(),
                workspace_id: "ws-1".into(),
                status: "payment_pending".into(),
                target_title: Some("Unpaid course".into()),
                starts_at: None,
                event_id: None,
                course_id: Some("c-2".into()),
                payment_mode: Some("paid".into()),
                check_in_code: None,
            },
        ];
        view.state.enrollments_state = super::EnrollmentsListState::Ready;
        activate_context_tab(&mut view, "/learning", "My learning");
        view.refresh_page_context();
        let prompt = context_prompt(&view, "native");
        assert!(prompt.contains("Confirmed course"));
        assert!(
            !prompt.contains("Unpaid course"),
            "the learning page hides unpaid courses, so its context must too"
        );
    }

    #[test]
    fn course_context_keeps_route_identity_before_detail_loads() {
        let mut view = view();
        activate_context_tab(
            &mut view,
            "/w/2046/courses/course-a/learn?issue=unit-a",
            "First task",
        );
        view.refresh_page_context();
        let page = view.page_context.visible().unwrap();
        let course = page.course.unwrap();
        assert_eq!(course.id, "course-a");
        assert_eq!(course.unit.unwrap().id, "unit-a");
        assert_eq!(page.body, crate::page_context::PageBody::Loading);
        view.state.course_detail_started = true;
        view.state.tabs.push(super::state::PaneTab::page(
            "/w/2046/courses/course-b/learn",
            "Second course",
        ));
        view.state.active_tab = Some("page:/w/2046/courses/course-b/learn".into());
        view.navigate("/w/2046/courses/course-b/learn");
        assert!(!view.state.course_detail_started);
        view.refresh_page_context();
        assert_eq!(
            view.page_context.visible().unwrap().course.unwrap().id,
            "course-b"
        );
    }

    #[test]
    fn course_context_workspace_follows_the_route_slug() {
        let mut view = view();
        view.state
            .workspaces
            .adopt(vec![cgc_platform::workspace::WorkspaceSummary {
                id: "route-workspace".into(),
                slug: "2046".into(),
                name: "Route workspace".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            }]);
        activate_context_tab(&mut view, "/w/2046/courses/course-a/learn", "Course");
        view.state
            .course_detail
            .adopt(cgc_courses::catalog::CourseDetail {
                id: "course-a".into(),
                title: "Course A".into(),
                description: None,
                status: "published".into(),
                visibility: "public".into(),
                workspace_id: Some("course-workspace".into()),
                pricing_enabled: false,
                enrollment_policy: "open".into(),
                enrollment_badge: None,
                available_price_tiers: Vec::new(),
                enrollment_status: None,
                revision_number: Some(3),
            });
        view.refresh_page_context();
        assert_eq!(
            view.page_context.visible().unwrap().workspace_id.as_deref(),
            Some("route-workspace"),
            "the route slug decides the workspace, not the course detail"
        );

        // 站点级学习页不借用当前工作区，即使课程详情自带归属。
        activate_context_tab(&mut view, "/courses/course-a/learn", "Public course");
        view.refresh_page_context();
        assert_eq!(
            view.page_context.visible().unwrap().workspace_id,
            None,
            "site-level pages must not borrow the selected workspace"
        );
    }

    #[test]
    fn agent_workspace_prefers_route_then_course_then_session() {
        let mut view = view();
        view.state.workspaces.adopt(vec![
            cgc_platform::workspace::WorkspaceSummary {
                id: "ws-alpha".into(),
                slug: "alpha".into(),
                name: "Alpha".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            },
            cgc_platform::workspace::WorkspaceSummary {
                id: "ws-beta".into(),
                slug: "beta".into(),
                name: "Beta".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            },
        ]);
        activate_context_tab(&mut view, "/w/alpha/courses", "Courses");
        assert_eq!(view.agent_workspace_id().as_deref(), Some("ws-alpha"));

        activate_context_tab(&mut view, "/courses/course-b/learn", "Public course");
        view.state
            .course_detail
            .adopt(cgc_courses::catalog::CourseDetail {
                id: "course-b".into(),
                title: "Course B".into(),
                description: None,
                status: "published".into(),
                visibility: "public".into(),
                workspace_id: Some("ws-beta".into()),
                pricing_enabled: false,
                enrollment_policy: "open".into(),
                enrollment_badge: None,
                available_price_tiers: Vec::new(),
                enrollment_status: None,
                revision_number: Some(1),
            });
        assert_eq!(
            view.agent_workspace_id().as_deref(),
            Some("ws-beta"),
            "site-level course pages use the course owner for tool parameters"
        );

        activate_context_tab(&mut view, "/learning", "My learning");
        assert_eq!(
            view.agent_workspace_id().as_deref(),
            Some("ws-alpha"),
            "pages without a course fall back to the session workspace"
        );
    }

    #[test]
    fn agent_workspace_keeps_enrolled_non_member_course_owner() {
        let mut view = view();
        view.state
            .workspaces
            .adopt(vec![cgc_platform::workspace::WorkspaceSummary {
                id: "ws-alpha".into(),
                slug: "alpha".into(),
                name: "Alpha".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            }]);
        activate_context_tab(&mut view, "/courses/course-b/learn", "Public course");
        view.state
            .course_detail
            .adopt(cgc_courses::catalog::CourseDetail {
                id: "course-b".into(),
                title: "Course B".into(),
                description: None,
                status: "published".into(),
                visibility: "public".into(),
                workspace_id: Some("ws-owner".into()),
                pricing_enabled: false,
                enrollment_policy: "open".into(),
                enrollment_badge: None,
                available_price_tiers: Vec::new(),
                enrollment_status: Some("confirmed".into()),
                revision_number: Some(1),
            });
        assert_eq!(
            view.agent_workspace_id().as_deref(),
            Some("ws-owner"),
            "已报名公开课的非成员学员必须保留报名/学习投影返回的 owner，不能按 can_access 丢弃"
        );
        assert!(
            !view
                .state
                .workspaces
                .workspaces()
                .iter()
                .any(|workspace| workspace.id == "ws-owner"),
            "测试前提：owner 工作区不是本人工作区列表成员"
        );
    }

    #[test]
    fn loading_a_course_under_the_wrong_slug_canonicalizes_the_route() {
        let mut view = view();
        // R16：下面的 `canonicalize_course_route` 会触发 `navigate` → 整文件持久化，
        // 必须写进夹具安装的隔离文件，而不是开发者真实状态文件。
        let isolated = std::path::PathBuf::from(
            std::env::var_os("CGC_WORKSPACE_STATE_FILE").expect("隔离状态文件已安装"),
        );
        let developer_file = cgc_platform::paths::AppPaths::from_env().workspace_state_file();
        let developer_before = default_state_digest(&developer_file);
        view.state.workspaces.adopt(vec![
            cgc_platform::workspace::WorkspaceSummary {
                id: "ws-alpha".into(),
                slug: "alpha".into(),
                name: "Alpha".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            },
            cgc_platform::workspace::WorkspaceSummary {
                id: "ws-beta".into(),
                slug: "beta".into(),
                name: "Beta".into(),
                my_role_names: Vec::new(),
                member_count: None,
                can_access: true,
            },
        ]);
        activate_context_tab(&mut view, "/w/alpha/courses/course-b/learn", "Course B");
        let detail = cgc_courses::catalog::CourseDetail {
            id: "course-b".into(),
            title: "Course B".into(),
            description: None,
            status: "published".into(),
            visibility: "public".into(),
            workspace_id: Some("ws-beta".into()),
            pricing_enabled: false,
            enrollment_policy: "open".into(),
            enrollment_badge: None,
            available_price_tiers: Vec::new(),
            enrollment_status: None,
            revision_number: Some(1),
        };
        view.canonicalize_course_route(&detail);
        let current = view.current.as_ref().expect("route");
        assert_eq!(current.route.id, "courses.learning");
        assert_eq!(current.params.get("slug").map(String::as_str), Some("beta"));
        assert_eq!(
            view.page_context.visible(),
            None,
            "context refreshes on the next render, not mid-navigation"
        );
        assert!(
            isolated.exists(),
            "导航必须把工作区状态写进用例隔离文件（{isolated:?}）"
        );
        assert_eq!(
            default_state_digest(&developer_file),
            developer_before,
            "单测不得创建或改写开发者真实状态文件（{developer_file:?}）"
        );
    }

    #[test]
    fn failed_course_detail_reports_unavailable_page_context_with_course_identity() {
        let mut view = view();
        view.state.tabs.push(super::state::PaneTab::page(
            "/w/2046/courses/course-a",
            "Course A",
        ));
        view.state.active_tab = Some("page:/courses/course-a".into());
        view.navigate("/w/2046/courses/course-a");
        view.state
            .course_detail
            .fail(&cgc_courses::catalog::CoursesError::Transport(
                "request failed".into(),
            ));
        view.refresh_page_context();
        let context = view.page_context.visible().unwrap();
        assert!(matches!(
            context.body,
            crate::page_context::PageBody::Unavailable(_)
        ));
        assert_eq!(context.course.unwrap().id, "course-a");
    }

    #[test]
    fn breadcrumb_sections_follow_route() {
        let mut view = view();
        view.navigate("/w/2046/events");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("events.list.title")
        );
        view.navigate("/w/2046/courses/00dcc9a9-3876-4018-ab52-bcf1f0e4e05c/learn");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("courses.catalog.title")
        );
        view.navigate("/w/2046");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("account.workspace.overview")
        );
        view.navigate("/courses");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("courses.public.title")
        );
        view.navigate("/events");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("events.public.title")
        );
        view.navigate("/participations");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("events.participations.title")
        );
        view.navigate("/courses/c-1/learn");
        assert_eq!(
            view.breadcrumb_context().map(|(label, _)| label),
            Some("courses.public.title")
        );
    }

    #[test]
    fn public_course_detail_switch_resets_the_loaded_detail() {
        let mut view = view();
        view.navigate("/courses/c-1");
        view.state.course_detail_started = true;
        view.selected_tier = Some("tier-from-a".into());
        view.navigate("/courses/c-2");
        assert!(
            !view.state.course_detail_started,
            "switching course ids must drop the previous detail"
        );
        assert_eq!(
            view.selected_tier, None,
            "switching courses must drop a stale tier selection"
        );
    }

    #[test]
    fn list_cache_reloads_after_crossing_a_detail_page() {
        use cgc_courses::catalog::{CoursesListState, FakeCoursesApi};
        use cgc_platform::workspace::{OfferingScope, WorkspaceScope};

        let mut view = view();
        view.navigate("/w/2046/courses");
        view.courses = cgc_courses::catalog::CourseCatalogService::new(std::sync::Arc::new(
            FakeCoursesApi::with_seed(2),
        ));
        view.courses.begin_first_load();
        let scope = WorkspaceScope {
            workspace_id: "ws-1".into(),
            epoch: 1,
        };
        let page = view
            .courses
            .fetch(None, OfferingScope::Workspace(&scope))
            .expect("page");
        view.courses.adopt_page(page);
        view.courses_started = true;
        view.courses_scope = Some(crate::routing::ListScope::Workspace);

        view.navigate("/w/2046/courses/c-1");
        assert_eq!(
            view.courses.state(),
            &CoursesListState::Ready,
            "same-face detail navigation keeps the cache"
        );
        view.navigate("/courses");
        assert_eq!(view.courses.state(), &CoursesListState::Idle);
        assert!(!view.courses_started);
        assert_eq!(view.courses_scope, None);
    }

    #[test]
    fn switching_workspaces_resets_list_caches() {
        use cgc_courses::catalog::{CoursesListState, FakeCoursesApi};
        use cgc_platform::workspace::{OfferingScope, WorkspaceScope};

        let mut view = view();
        view.navigate("/w/2046/courses");
        view.courses = cgc_courses::catalog::CourseCatalogService::new(std::sync::Arc::new(
            FakeCoursesApi::with_seed(4),
        ));
        view.courses.begin_first_load();
        let page = view
            .courses
            .fetch(
                None,
                OfferingScope::Workspace(&WorkspaceScope {
                    workspace_id: "ws-1".into(),
                    epoch: 0,
                }),
            )
            .expect("page");
        view.courses.adopt_page(page);
        view.courses_scope = Some(crate::routing::ListScope::Workspace);

        view.navigate("/w/other/courses");
        assert_eq!(
            view.courses.state(),
            &CoursesListState::Idle,
            "switching workspaces must invalidate list caches"
        );
        assert_eq!(view.courses_scope, None);
    }

    #[test]
    fn switching_between_public_and_workspace_resets_list_cache() {
        use cgc_courses::catalog::{CoursesListState, FakeCoursesApi};
        use cgc_platform::workspace::OfferingScope;

        let mut view = view();
        view.courses = cgc_courses::catalog::CourseCatalogService::new(std::sync::Arc::new(
            FakeCoursesApi::with_seed(4),
        ));
        view.courses.begin_first_load();
        let page = view
            .courses
            .fetch(None, OfferingScope::Public)
            .expect("page");
        view.courses.adopt_page(page);
        view.courses_scope = Some(crate::routing::ListScope::Public);
        assert_eq!(view.courses.state(), &CoursesListState::Ready);

        view.navigate("/courses");
        view.navigate("/w/2046/courses");
        assert_eq!(
            view.courses.state(),
            &CoursesListState::Idle,
            "switching data faces must invalidate the list cache"
        );
        assert!(!view.courses_started);
    }

    #[test]
    fn public_learning_route_resolves_without_a_workspace() {
        let mut view = view();
        view.navigate("/courses/c-1/learn");
        assert_eq!(
            view.current().map(|route| route.id),
            Some("courses.public_learning")
        );
        assert_eq!(
            view.current_match()
                .and_then(|route_match| route_match.params.get("id"))
                .map(String::as_str),
            Some("c-1")
        );
        assert!(
            !crate::routing::requires_workspace("courses.public_learning"),
            "public learning must stay reachable without a workspace"
        );
    }

    #[test]
    fn repeated_view_keeps_the_workspace_state_process_lock() {
        let _first = view();
        let _second = view();
        WORKSPACE_STATE_ISOLATION.with(|isolation| {
            let isolation = isolation.borrow();
            let guard = isolation.as_ref().expect("workspace state guard installed");
            assert!(
                guard._env_lock.holds_process_lock(),
                "同一用例第二次 view() 必须复用首个隔离 guard，不能退化成空壳后释放真锁"
            );
        });
    }

    #[test]
    fn navigate_slash_uses_the_last_workspace() {
        let mut with_last = view();
        with_last.last_workspace_slug = Some("2046".into());
        with_last.navigate("/");
        assert_eq!(
            with_last.current().map(|route| route.id),
            Some("account.workspace")
        );
        assert_eq!(
            with_last
                .current_match()
                .and_then(|route_match| route_match.params.get("slug"))
                .map(String::as_str),
            Some("2046")
        );

        let mut fresh = view();
        fresh.last_workspace_slug = None;
        fresh.navigate("/");
        assert_eq!(
            fresh.current().map(|route| route.id),
            Some("courses.learning_home")
        );
    }

    #[test]
    fn my_learning_is_default_landing_and_login_target() {
        let mut view = view();
        assert_eq!(
            view.current().map(|route| route.id),
            Some("courses.learning_home")
        );
        view.finish_login(Ok(fake_signed_in()));
        assert_eq!(
            view.current().map(|route| route.id),
            Some("courses.learning_home")
        );
    }

    #[test]
    fn learning_and_participation_routes_are_registered() {
        let registry = build_registry().expect("registry builds");
        assert!(registry.find("courses.learning_home").is_some());
        assert!(registry.find("events.participations").is_some());
    }

    #[test]
    fn shortcut_kbd_parses_settings_shortcuts() {
        for stroke in ["cmd-,", "ctrl-,"] {
            assert!(gpui_kit::Keystroke::parse(stroke).is_ok(), "{stroke}");
        }
    }

    #[test]
    fn slash_candidates_filter_fuzzily_and_group_commands_before_skills() {
        let commands = vec![
            CommandView {
                name: "review".into(),
                description: "Review changes".into(),
                requires_argument: false,
            },
            CommandView {
                name: "review-branch".into(),
                description: "Review branch".into(),
                requires_argument: false,
            },
            CommandView {
                name: "answer-me-with-html".into(),
                description: "Skill".into(),
                requires_argument: false,
            },
            CommandView {
                name: "plan".into(),
                description: "Plan".into(),
                requires_argument: false,
            },
        ];
        let filtered = slash_candidates(&commands, "/rev");
        assert_eq!(
            filtered
                .iter()
                .map(|candidate| commands[candidate.command_index].name.as_str())
                .collect::<Vec<_>>(),
            vec!["review", "review-branch"]
        );
        assert!(filtered
            .iter()
            .all(|candidate| candidate.group == "Commands"));

        let all = slash_candidates(&commands, "/");
        assert_eq!(all[0].group, "Commands");
        assert_eq!(all.last().unwrap().group, "Skills");
        assert!(fuzzy_score("rvw", "review").is_some());
        assert!(fuzzy_score("xyz", "review").is_none());
        assert!(slash_query("/review arg").is_none());
    }

    #[test]
    fn copied_agent_response_excludes_thinking_and_previous_turns() {
        let thread = ConversationThread {
            entries: vec![
                ConversationEntry::User {
                    text: "first".into(),
                },
                ConversationEntry::Assistant {
                    text: "answer one".into(),
                },
                ConversationEntry::Thinking {
                    text: "private reasoning".into(),
                    expanded: false,
                    duration_ms: None,
                },
                ConversationEntry::Assistant {
                    text: "answer two".into(),
                },
                ConversationEntry::User {
                    text: "second".into(),
                },
                ConversationEntry::Assistant {
                    text: "answer three".into(),
                },
            ],
            ..Default::default()
        };
        let view = thread.row_view();
        assert_eq!(
            view.turn_copy_text(3).as_deref(),
            Some("answer one\n\nanswer two")
        );
        assert_eq!(view.turn_copy_text(5).as_deref(), Some("answer three"));
        assert!(!view
            .turn_copy_text(3)
            .unwrap_or_default()
            .contains("private reasoning"));
        assert_eq!(
            ConversationThread::default().row_view().turn_copy_text(0),
            None
        );
        assert_eq!(
            view.turn_copy_text(99),
            None,
            "越界由调用方忽略，不再返回最后一条"
        );
    }

    #[test]
    fn acp_rows_use_shared_turn_gating() {
        let thread = ConversationThread {
            entries: vec![
                ConversationEntry::User { text: "q1".into() },
                ConversationEntry::Assistant { text: "a1".into() },
                ConversationEntry::ToolCall {
                    tool_call_id: "call-1".into(),
                    title: "read_file".into(),
                    name: Some("read_file".into()),
                    kind: "Read".into(),
                    status: "completed".into(),
                    args: Some("{\"path\":\"a.rs\"}".into()),
                    output: Some("ok".into()),
                    locations: Vec::new(),
                    expanded: false,
                },
                ConversationEntry::Assistant { text: "a2".into() },
                ConversationEntry::User { text: "q2".into() },
                ConversationEntry::Assistant { text: "a3".into() },
            ],
            ..Default::default()
        };
        let view = thread.row_view();
        assert_eq!(view.finalized_turn_end(3), Some(true));
        assert_eq!(
            view.finalized_turn_end(1),
            Some(false),
            "工具调用之后还有回复，不是回合末"
        );
        assert_eq!(view.turn_copy_text(3).as_deref(), Some("a1\n\na2"));
        let plan = view.action_plan(5, false, false).expect("底部条");
        assert_eq!(plan.scroll_to_user, Some(4));
        assert!(plan.scroll_to_top);
        assert_eq!(
            view.action_plan(5, true, false),
            None,
            "流式生成中隐藏底部条"
        );
        assert!(view.finalized_turn_end(5).is_none(), "线程末尾交给底部兜底");
    }

    #[test]
    fn stale_session_load_errors_are_detected() {
        assert!(RootView::is_stale_session_error(
            "acp connection: Internal error: \"session/load: Internal error: no rollout found for thread id abc\""
        ));
        assert!(RootView::is_stale_session_error(
            "no rollout found for thread id abc"
        ));
        assert!(!RootView::is_stale_session_error("agent process exited"));
        assert!(!RootView::is_stale_session_error(
            "managed node runtime missing"
        ));
        assert!(RootView::should_retry_stale_session(
            true,
            "session/load: no rollout found"
        ));
        assert!(!RootView::should_retry_stale_session(
            false,
            "session/load: no rollout found"
        ));
        assert!(!RootView::should_retry_stale_session(
            true,
            "agent process exited"
        ));
    }

    #[test]
    fn settings_shortcut_is_cmd_or_ctrl_comma() {
        let mac = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                platform: true,
                ..Default::default()
            },
            key: ",".to_string(),
            key_char: None,
        };
        assert!(RootView::is_settings_shortcut(&mac));

        let windows = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                control: true,
                ..Default::default()
            },
            key: ",".to_string(),
            key_char: None,
        };
        assert!(RootView::is_settings_shortcut(&windows));

        let plain = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers::default(),
            key: ",".to_string(),
            key_char: Some(",".to_string()),
        };
        assert!(!RootView::is_settings_shortcut(&plain));
    }

    #[test]
    fn threads_sidebar_shortcut_is_alt_cmd_or_alt_ctrl_j() {
        let mac = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                platform: true,
                alt: true,
                ..Default::default()
            },
            key: "j".to_string(),
            key_char: None,
        };
        assert!(RootView::is_threads_sidebar_shortcut(&mac));

        let windows = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                control: true,
                alt: true,
                ..Default::default()
            },
            key: "j".to_string(),
            key_char: None,
        };
        assert!(RootView::is_threads_sidebar_shortcut(&windows));

        // 不带 alt 的 Cmd/Ctrl+J 仍是 Agent Panel 快捷键（Zed 把两者分开）。
        let agent_panel = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                platform: true,
                ..Default::default()
            },
            key: "j".to_string(),
            key_char: None,
        };
        assert!(!RootView::is_threads_sidebar_shortcut(&agent_panel));
        assert!(RootView::is_agent_panel_shortcut(&agent_panel));

        let shift = gpui_kit::Keystroke {
            modifiers: gpui_kit::Modifiers {
                platform: true,
                alt: true,
                shift: true,
                ..Default::default()
            },
            key: "j".to_string(),
            key_char: None,
        };
        assert!(!RootView::is_threads_sidebar_shortcut(&shift));
    }

    #[test]
    fn starts_on_my_learning_signed_out() {
        let view = view();
        assert_eq!(
            view.current().map(|route| route.id),
            Some("courses.learning_home")
        );
        assert_eq!(view.language(), Language::Zh);
        assert_eq!(view.preference(), ThemePreference::System);
        assert!(
            !view.is_signed_in(),
            "fresh session must show the login page"
        );
    }

    #[test]
    fn fake_login_switches_guard_to_signed_in_and_back() {
        let mut view = view();
        view.session_mut()
            .sign_in("demo@example.com", "demo")
            .expect("fake login");
        assert!(view.is_signed_in());

        view.session_mut().sign_out_local();
        assert!(
            !view.is_signed_in(),
            "sign out must return to the login page"
        );
    }

    #[test]
    fn finish_login_success_enters_shell() {
        let mut view = view();
        view.finish_login(Ok(fake_signed_in()));
        assert!(view.is_signed_in());
        assert!(view.login_error().is_none());
    }

    #[test]
    fn missing_linux_secret_tool_has_actionable_error() {
        let missing = LoginError::from_auth_error(&AuthError::Storage(
            "cannot persist session: secret-tool is not installed".to_string(),
        ));
        assert_eq!(missing.key(), Key::AppAuthErrorKeychainLinux);
        let generic = LoginError::from_auth_error(&AuthError::Storage(
            "OS keychain is not available on this platform".to_string(),
        ));
        assert_eq!(generic.key(), Key::AppAuthErrorKeychain);
    }

    #[test]
    fn pending_deep_link_is_consumed_after_login() {
        let mut view = view();
        view.pending_link = Some("/learning".to_string());
        view.finish_login(Ok(fake_signed_in()));
        assert_eq!(
            view.current().map(|route| route.id),
            Some("courses.learning_home")
        );
        assert!(view.pending_link.is_none());
    }

    #[test]
    fn finish_login_invalid_credentials_shows_error() {
        let mut view = view();
        view.finish_login(Err(AuthError::InvalidCredentials));
        assert!(!view.is_signed_in());
        assert!(view.login_error().is_some());
    }

    #[test]
    fn bad_credentials_keep_signed_out() {
        let mut view = view();
        assert!(view
            .session_mut()
            .sign_in("demo@example.com", "nope")
            .is_err());
        assert!(!view.is_signed_in());
    }

    #[test]
    fn toggling_language_changes_labels() {
        let mut view = view();
        let before = translate(view.language(), Key::AppEmptyTitle);
        view.toggle_language();
        let after = translate(view.language(), Key::AppEmptyTitle);
        assert_ne!(before, after);
        view.toggle_language();
        assert_eq!(translate(view.language(), Key::AppEmptyTitle), before);
    }

    /// 终端默认目录优先级：上次 cwd → agent 工作区 → home。方案 A 的锚点是 agent 工作区。
    #[test]
    fn terminal_cwd_prefers_last_then_scope_then_home() {
        let last = Path::new("/tmp/last");
        let scope = Path::new("/tmp/scope");
        let home = Path::new("/Users/me");

        assert_eq!(
            terminal_cwd(Some(last), Some(scope), Some(home)),
            Some(last),
            "同一进程内关闭重开：沿用上次目录"
        );
        assert_eq!(
            terminal_cwd(None, Some(scope), Some(home)),
            Some(scope),
            "首次打开：落在 agent 工作区，而不是 home"
        );
        assert_eq!(
            terminal_cwd(None, None, Some(home)),
            Some(home),
            "agent 未初始化：退回 home"
        );
        assert_eq!(
            terminal_cwd(None, None, None),
            None,
            "都没有时交给 shell 默认"
        );
    }

    #[test]
    fn cycling_theme_visits_all_preferences() {
        let mut view = view();
        assert_eq!(view.cycle_theme(), ThemePreference::Light);
        assert_eq!(view.cycle_theme(), ThemePreference::Dark);
        assert_eq!(view.cycle_theme(), ThemePreference::System);
    }

    #[test]
    fn navigate_to_event_detail_captures_id_param() {
        let mut view = view();
        view.navigate("/w/2046/events/evt-007");
        assert_eq!(view.current().map(|route| route.id), Some("events.detail"));
        assert_eq!(
            view.current_match()
                .and_then(|route_match| route_match.params.get("id"))
                .map(String::as_str),
            Some("evt-007")
        );
        assert_eq!(
            view.current_match()
                .and_then(|route_match| route_match.params.get("slug"))
                .map(String::as_str),
            Some("2046")
        );

        view.navigate("/events/evt-008");
        assert_eq!(
            view.current().map(|route| route.id),
            Some("events.public_detail")
        );
        assert_eq!(
            view.current_match()
                .and_then(|route_match| route_match.params.get("id"))
                .map(String::as_str),
            Some("evt-008")
        );
    }

    #[test]
    fn selecting_a_registered_route_updates_current() {
        let mut view = view();
        let events = view
            .registry
            .routes()
            .iter()
            .find(|route| route.id == "events.list")
            .copied()
            .expect("events route registered");
        view.select(events);
        assert_eq!(view.current().map(|route| route.id), Some("events.list"));
    }

    #[test]
    fn auto_start_only_in_password_view_when_idle() {
        let mut view = view();
        view.login_mode = LoginMode::Password;
        view.wechat_login = WechatLoginView::Idle;
        assert!(view.should_auto_start_wechat());

        view.wechat_login = WechatLoginView::Starting;
        assert!(!view.should_auto_start_wechat());

        view.wechat_login = WechatLoginView::Idle;
        view.login_mode = LoginMode::Reset;
        assert!(!view.should_auto_start_wechat());
    }

    #[test]
    fn switching_login_views_resets_scan_state_and_stops_the_poller() {
        let mut view = view();
        let generation = view.wechat_generation;

        // 切视图：扫码状态归零、轮询代数前进。
        view.switch_login_mode(LoginMode::Reset);
        assert_eq!(view.login_mode, LoginMode::Reset);
        assert_eq!(view.wechat_login, WechatLoginView::Idle);
        assert_eq!(view.wechat_generation, generation + 1);

        // 回到密码视图：同样重置，等待 render 重新出码。
        view.wechat_login = WechatLoginView::Expired;
        view.switch_login_mode(LoginMode::Password);
        assert_eq!(view.login_mode, LoginMode::Password);
        assert_eq!(view.wechat_login, WechatLoginView::Idle);
        assert_eq!(view.wechat_generation, generation + 2);
    }

    /// 回归：从 native（CGC Agent）切到外部 ACP agent 时，Agent Panel 必须离开
    /// native 视图。只写 chat_state 而不同步内存态，会让 ACP 会话在后台建出来
    /// 却看不见（面板停在 native 视图）。
    #[test]
    fn selecting_external_agent_leaves_native_chat_mode() {
        let state_file =
            std::env::temp_dir().join(format!("cgc-chat-state-select-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&state_file);
        // 隔离 chat_state 读写：测试不写本机真实状态，也不受已有登录/模式影响。
        std::env::set_var("CGC_CHAT_STATE_FILE", &state_file);

        let mut view = view();
        view.native_chat_mode = true;
        assert!(view.native_chat_mode, "前置条件：面板先处在 native 模式");
        view.chat.sessions = vec![cgc_platform::acp::connection::SessionSummary {
            session_id: "dsh-remote-only".into(),
            title: Some("DSH history".into()),
            updated_at: None,
        }];
        view.chat.restore_via_resume = true;

        view.reset_chat_for_external_agent("claude_code", "Claude Code");

        assert_eq!(view.chat.selected_agent.as_deref(), Some("claude_code"));
        assert!(
            !view.native_chat_mode,
            "Agent Panel 仍停在 native 视图：ACP 会话建出来也看不见"
        );
        assert!(
            view.chat.sessions.is_empty(),
            "切换 agent 必须丢弃旧 session/list"
        );
        assert!(
            !view.chat.restore_via_resume,
            "新 agent 不能继承 DSH 的恢复方式"
        );
        assert_eq!(
            crate::chat_state::load_native_chat_mode(),
            Some(false),
            "持久化模式也要落回 ACP"
        );

        std::env::remove_var("CGC_CHAT_STATE_FILE");
        let _ = std::fs::remove_file(&state_file);
    }

    #[test]
    fn upgrade_overlay_selects_expected_title_and_fallback_message() {
        let upgrade = cgc_platform::api::UpgradeNotice {
            code: "client_upgrade_required".into(),
            message: "".into(),
            min_version: Some("0.2.0".into()),
            download_url: None,
        };
        assert_eq!(
            super::upgrade_overlay_title_key(&upgrade),
            Key::PlatformUpgradeTitle
        );
        assert_eq!(
            super::upgrade_overlay_message(&upgrade, Language::Zh),
            translate(Language::Zh, Key::PlatformUpgradeDefaultMessage)
        );

        let blocked = cgc_platform::api::UpgradeNotice {
            code: "client_version_blocked".into(),
            message: "已停用".into(),
            min_version: None,
            download_url: None,
        };
        assert_eq!(
            super::upgrade_overlay_title_key(&blocked),
            Key::PlatformUpgradeBlockedTitle
        );

        let disabled = cgc_platform::api::UpgradeNotice {
            code: "desktop_client_disabled".into(),
            message: "".into(),
            min_version: None,
            download_url: None,
        };
        assert_eq!(
            super::upgrade_overlay_title_key(&disabled),
            Key::PlatformUpgradeDisabledTitle
        );
        assert_eq!(
            super::upgrade_overlay_message(&disabled, Language::En),
            translate(Language::En, Key::PlatformUpgradeDisabledMessage)
        );
    }

    #[test]
    fn upgrade_overlay_state_preserves_signed_in_session_and_resets_validation_on_retry() {
        let _guard = super::upgrade_latch_test_lock();
        cgc_platform::api::clear_upgrade_notice();
        let _isolation = isolate_workspace_state();

        let mut root = view();
        root.finish_login(Ok(fake_signed_in()));
        root.session_checked = true;

        let notice = cgc_platform::api::UpgradeNotice {
            code: "desktop_client_disabled".into(),
            message: "临时维护中".into(),
            min_version: Some("0.2.0".into()),
            download_url: Some("https://codingirlsclub.com/releases".into()),
        };
        cgc_platform::api::record_upgrade_notice(notice.clone());

        assert!(root.apply_upgrade_notice(notice.clone()));
        assert!(!root.apply_upgrade_notice(notice.clone()));
        assert!(
            root.is_signed_in(),
            "426 upgrade/kill-switch 绝不可触发 force_sign_out"
        );
        assert_eq!(root.upgrade_notice.as_ref(), Some(&notice));

        root.clear_upgrade_overlay_state();
        assert!(root.is_signed_in(), "点击重试后仍应保持原登录会话");
        assert_eq!(root.upgrade_notice, None);
        assert!(!root.session_checked, "登录后重试应重新校验 session");
        assert_eq!(cgc_platform::api::upgrade_notice(), None);
    }
}

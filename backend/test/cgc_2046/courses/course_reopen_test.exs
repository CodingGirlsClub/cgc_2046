defmodule Cgc2046.Courses.CourseReopenTest do
  @moduledoc """
  Course `:reopen`（closed → open）与清空 registration_deadline 立即恢复报名契约：
  - 过期 registration_deadline 经 EventLifecycleWorker 不再自动关课，清空截止后
    同事务同步名额账本缓存，学员立即可以报名；
  - 已 closed 课程经 `:reopen` 恢复 open 并同事务同步名额账本，学员立即可以报名；
  - ends_at 已过时拒绝 reopen（稳定 code `course_ends_at_passed`），修改或清空
    ends_at 后可 reopen；
  - 非 closed 状态（draft / open / cancelled）拒绝 reopen；
  - 平台管理员可治理 reopen 并落一行 `admin_course_reopen` 审计日志。
  """

  use Cgc2046Web.ConnCase, async: true
  use Oban.Testing, repo: Cgc2046.Repo

  alias Cgc2046.Accounts.AdminActionLog
  alias Cgc2046.AccountsFixtures, as: Fixtures
  alias Cgc2046.Admission.{CapacityLedger, Enrollment}
  alias Cgc2046.Courses.Course
  alias Cgc2046.Errors.BusinessError
  alias Cgc2046.Events.EventLifecycleWorker
  alias Cgc2046.EventsFixtures, as: EventFixtures

  require Ash.Query

  defp enroll(course, workspace, learner) do
    Enrollment
    |> Ash.Changeset.for_create(:create_enrollment, %{
      course_id: course.id,
      user_id: learner.id
    })
    |> Ash.create(tenant: workspace.id, actor: learner)
  end

  test "open 课程过报名截止后保持 open；清空截止时间同事务同步账本并立即允许报名" do
    %{owner: owner, workspace: workspace} = Fixtures.workspace_with_member()
    learner = Fixtures.register_user("deadline-clear-learner")

    course =
      EventFixtures.create_course(workspace, owner, %{
        registration_deadline: DateTime.add(DateTime.utc_now(), -1, :hour)
      })

    assert :ok = CapacityLedger.sync_from_offering(course)

    # 定时任务跑完仍保持 open（不提前关课）
    assert :ok = perform_job(EventLifecycleWorker, %{})
    assert Ash.get!(Course, course.id, authorize?: false).status == :open

    # 截止已过时拒绝报名
    assert {:error, %Ash.Error.Invalid{errors: errors}} = enroll(course, workspace, learner)

    assert Enum.any?(
             errors,
             &match?(
               %BusinessError{code: "enrollment_target_not_open_or_registration_closed"},
               &1
             )
           )

    # 管理员清空报名截止时间（不跑 Oban 异步消费，验证同事务同步账本）
    assert {:ok, updated} =
             course
             |> Ash.Changeset.for_update(:update, %{registration_deadline: nil},
               tenant: workspace.id,
               actor: owner
             )
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert is_nil(updated.registration_deadline)
    assert Ash.load!(updated, :enrollment_badge, authorize?: false).enrollment_badge == :enrolling

    assert {:ok, ledger} = CapacityLedger.fetch_by_offering(:course, course.id)
    assert ledger.status == :open
    assert is_nil(ledger.registration_deadline)

    assert {:ok, enrollment} = enroll(updated, workspace, learner)
    assert enrollment.status == :confirmed
  end

  test "已 closed 课程清空截止仍不可报名；reopen 后同事务同步账本并立即允许报名" do
    %{owner: owner, workspace: workspace} = Fixtures.workspace_with_member()
    learner = Fixtures.register_user("reopen-learner")

    course =
      EventFixtures.create_course(workspace, owner, %{
        registration_deadline: DateTime.add(DateTime.utc_now(), -2, :hour)
      })

    assert {:ok, closed} =
             course
             |> Ash.Changeset.for_update(:close, %{}, tenant: workspace.id, actor: owner)
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert :ok = CapacityLedger.sync_from_offering(closed)

    # 先清空截止时间：status 仍是 closed，报名仍被拒绝
    assert {:ok, cleared} =
             closed
             |> Ash.Changeset.for_update(:update, %{registration_deadline: nil},
               tenant: workspace.id,
               actor: owner
             )
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert cleared.status == :closed
    assert {:error, %Ash.Error.Invalid{}} = enroll(cleared, workspace, learner)

    # reopen：closed → open，同事务同步账本，立即允许报名
    assert {:ok, reopened} =
             cleared
             |> Ash.Changeset.for_update(:reopen, %{}, tenant: workspace.id, actor: owner)
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert reopened.status == :open

    assert Ash.load!(reopened, :enrollment_badge, authorize?: false).enrollment_badge ==
             :enrolling

    assert {:ok, ledger} = CapacityLedger.fetch_by_offering(:course, course.id)
    assert ledger.status == :open
    assert is_nil(ledger.registration_deadline)

    assert {:ok, enrollment} = enroll(reopened, workspace, learner)
    assert enrollment.status == :confirmed
  end

  test "ends_at 已过时拒绝 reopen（course_ends_at_passed）；清空或顺延 ends_at 后可 reopen" do
    %{owner: owner, workspace: workspace} = Fixtures.workspace_with_member()

    course =
      EventFixtures.create_course(workspace, owner, %{
        ends_at: DateTime.add(DateTime.utc_now(), -1, :hour)
      })

    assert {:ok, closed} =
             course
             |> Ash.Changeset.for_update(:close, %{}, tenant: workspace.id, actor: owner)
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert {:error, %Ash.Error.Invalid{errors: errors}} =
             closed
             |> Ash.Changeset.for_update(:reopen, %{}, tenant: workspace.id, actor: owner)
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert Enum.any?(errors, &match?(%BusinessError{code: "course_ends_at_passed"}, &1))
    assert Ash.get!(Course, course.id, authorize?: false).status == :closed

    # 清空 ends_at 后允许 reopen
    assert {:ok, cleared} =
             closed
             |> Ash.Changeset.for_update(:update, %{ends_at: nil},
               tenant: workspace.id,
               actor: owner
             )
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert {:ok, reopened} =
             cleared
             |> Ash.Changeset.for_update(:reopen, %{}, tenant: workspace.id, actor: owner)
             |> Ash.update(tenant: workspace.id, actor: owner)

    assert reopened.status == :open
  end

  test "draft / open / cancelled 课程拒绝 reopen" do
    %{owner: owner, workspace: workspace} = Fixtures.workspace_with_member()

    draft =
      Course
      |> Ash.Changeset.for_create(:create, %{title: "草稿课", enrollment_policy: :open},
        tenant: workspace.id
      )
      |> Ash.create!(tenant: workspace.id, actor: owner)

    open = EventFixtures.create_course(workspace, owner)

    cancelled =
      EventFixtures.create_course(workspace, owner)
      |> Ash.Changeset.for_update(:cancel, %{}, tenant: workspace.id, actor: owner)
      |> Ash.update!(tenant: workspace.id, actor: owner)

    for {record, expected_status} <- [{draft, :draft}, {open, :open}, {cancelled, :cancelled}] do
      assert {:error, %Ash.Error.Invalid{} = err} =
               record
               |> Ash.Changeset.for_update(:reopen, %{}, tenant: workspace.id, actor: owner)
               |> Ash.update(tenant: workspace.id, actor: owner)

      assert Exception.message(err) =~ "cannot reopen from status=#{expected_status}"
    end
  end

  test "非成员平台管理员可 reopen closed 课程并落一行 admin_course_reopen" do
    %{owner: owner, workspace: workspace} = Fixtures.workspace_with_member()
    admin = Fixtures.platform_admin()

    closed =
      EventFixtures.create_course(workspace, owner)
      |> Ash.Changeset.for_update(:close, %{}, tenant: workspace.id, actor: owner)
      |> Ash.update!(tenant: workspace.id, actor: owner)

    assert {:ok, reopened} =
             closed
             |> Ash.Changeset.for_update(:reopen, %{}, tenant: workspace.id, actor: admin)
             |> Ash.update(tenant: workspace.id, actor: admin)

    assert reopened.status == :open

    logs =
      AdminActionLog
      |> Ash.Query.for_read(:read)
      |> Ash.Query.filter(action == :admin_course_reopen and target_id == ^closed.id)
      |> Ash.read!(authorize?: false)

    assert [log] = logs
    assert log.actor_id == admin.id
    assert log.target_type == :course
  end
end

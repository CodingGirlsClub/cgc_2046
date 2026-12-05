defmodule Cgc2046.CodeConventionsGuardTest do
  @moduledoc """
  Executable AST/source guards enforcing backend code conventions (E1-E4, E10):

  - E1: HTTP client boundary (`Req` only; forbid `:httpoison`/`HTTPoison`/`:httpc`; `Tesla` limited to SDK seam allowlist).
  - E2: Atom safety (zero tolerance for `unsafe_to_atom?: true` and `String.to_atom/1` in `lib/`).
  - E3a: Single module per file in `lib/` (exact ratchet on pre-existing multi-module files).
  - E3b: Predicate naming in `lib/` (forbid public `def is_*`; reserve `is_*` for guards).
  - E3c: Test process sync hygiene (exact per-file ratchet on `Process.sleep` and `Process.alive?`).
  - E4: Live-table index concurrency (`@disable_ddl_transaction true` + `concurrently: true` on migrations >= 20261201000000).
  - E10: `ProviderCatalog.domain_error_code/1` ↔ `LlmGatewayProviders.catalog_error/1` error atom parity.
  """

  use ExUnit.Case, async: true

  @lib_root Path.expand("../../lib", __DIR__)
  @test_root Path.expand("..", __DIR__)
  @migrations_root Path.expand("../../priv/repo/migrations", __DIR__)
  @self_rel_path "cgc_2046/code_conventions_guard_test.exs"
  @e4_min_timestamp "20261201000000"

  @tesla_sdk_seam_allowlist MapSet.new([
                              "cgc_2046/integrations/wechat/client.ex",
                              "cgc_2046/integrations/wechat/requester.ex",
                              "cgc_2046/integrations/wechat/url_link.ex",
                              "cgc_2046/integrations/wechat/url_scheme.ex",
                              "cgc_2046/payments/providers/alipay.ex",
                              "cgc_2046/payments/providers/wechat_pay.ex"
                            ])

  @multi_module_file_ratchet %{
    "cgc_2046/accounts/sponsorship_tier.ex" => 2,
    "cgc_2046/accounts/user.ex" => 2,
    "cgc_2046/curriculum/content.ex" => 2,
    "cgc_2046/events/venue.ex" => 2,
    "cgc_2046/integrations/wechat/requester.ex" => 2,
    "cgc_2046/offering/price_tier.ex" => 2,
    "cgc_2046/payments/providers/alipay.ex" => 2,
    "cgc_2046_web/plugs/graphql_introspection_guard.ex" => 2
  }

  @public_is_predicate_ratchet %{}

  @test_process_sync_ratchet %{
    "cgc_2046/learning/learning_flow_test.exs" => %{sleep: 1, alive?: 0},
    "cgc_2046/llm_gateway/payment_orders_test.exs" => %{sleep: 1, alive?: 0},
    "cgc_2046/mcp/course_prep_tools_test.exs" => %{sleep: 1, alive?: 0},
    "cgc_2046/payments/wechat_pay_test.exs" => %{sleep: 0, alive?: 2},
    "cgc_2046/workflows/jido_adapter_test.exs" => %{sleep: 0, alive?: 1},
    "cgc_2046/workflows/signal_subscriber_smoke_test.exs" => %{sleep: 1, alive?: 1},
    "cgc_2046/workflows/signal_subscriber_test.exs" => %{sleep: 6, alive?: 5},
    "support/signal_subscriber_fixtures/drain_claim.ex" => %{sleep: 1, alive?: 0}
  }

  setup_all do
    {:ok, lib_asts: lib_asts()}
  end

  test "E1) HTTP client boundary: forbid HTTPoison/:httpc everywhere and Tesla outside SDK seams",
       %{lib_asts: lib_asts} do
    offenders =
      for {rel, ast} <- lib_asts,
          hits = http_client_violations(rel, ast),
          hits != [] do
        {rel, hits}
      end

    assert offenders == [],
           "Forbidden HTTP client usage found. Use `Req` for all HTTP requests (Tesla is restricted to WeChat/Alipay SDK seams): #{inspect(offenders)}"

    missing_allowlist_files =
      @tesla_sdk_seam_allowlist
      |> Enum.reject(&File.exists?(Path.join(@lib_root, &1)))
      |> Enum.sort()

    assert missing_allowlist_files == [],
           "Stale Tesla SDK seam allowlist entries point to missing files: #{inspect(missing_allowlist_files)}"
  end

  test "E2) Atom safety: forbid unsafe_to_atom?: true and String.to_atom/1 across lib/",
       %{lib_asts: lib_asts} do
    offenders =
      for {rel, ast} <- lib_asts,
          hits = atom_safety_violations(ast),
          hits != [] do
        {rel, hits}
      end

    assert offenders == [],
           "Dynamic atom creation found in lib/. Use `String.to_existing_atom/1`, an explicit pattern match, or `:string` instead: #{inspect(offenders)}"
  end

  test "E3a) Single module per file in lib/ (ratcheted)", %{lib_asts: lib_asts} do
    actual =
      for {rel, ast} <- lib_asts,
          count = count_defmodules(ast),
          count > 1,
          into: %{} do
        {rel, count}
      end

    regressions =
      for {rel, count} <- actual,
          count > Map.get(@multi_module_file_ratchet, rel, 1) do
        {rel, %{actual: count, allowed: Map.get(@multi_module_file_ratchet, rel, 1)}}
      end
      |> Enum.sort()

    assert regressions == [],
           "Do not add or grow multi-module files in lib/ (one defmodule per file avoids circular dependencies): #{inspect(regressions)}"

    assert actual == @multi_module_file_ratchet,
           "Multi-module file ratchet changed; lower or remove resolved entries in @multi_module_file_ratchet to lock in the improvement.\nExpected: #{inspect(@multi_module_file_ratchet)}\nActual: #{inspect(actual)}"
  end

  test "E3b) Predicate naming: forbid public def is_* functions in lib/ (ratcheted)",
       %{lib_asts: lib_asts} do
    actual =
      for {rel, ast} <- lib_asts,
          preds = public_is_predicates(ast),
          preds != [],
          into: %{} do
        {rel, preds}
      end

    regressions =
      for {rel, preds} <- actual,
          allowed =
            @public_is_predicate_ratchet
            |> Map.to_list()
            |> Enum.find_value([], fn {k, v} -> if k == rel, do: v end),
          extra = preds -- allowed,
          extra != [] do
        {rel, extra}
      end
      |> Enum.sort()

    assert regressions == [],
           "Public `def is_*` predicates are forbidden (name predicates with trailing `?` without `is_`; reserve `is_*` for `defguard`/`defguardp`): #{inspect(regressions)}"

    assert actual == @public_is_predicate_ratchet,
           "Public `def is_*` ratchet changed; tighten @public_is_predicate_ratchet.\nExpected: #{inspect(@public_is_predicate_ratchet)}\nActual: #{inspect(actual)}"
  end

  test "E3c) Test process sync hygiene: no new Process.sleep or Process.alive? in test/ (ratcheted)" do
    actual =
      for {rel, ast} <- test_asts(),
          counts = count_process_sync_calls(ast),
          counts.sleep > 0 or counts.alive? > 0,
          into: %{} do
        {rel, counts}
      end

    regressions =
      for {rel, counts} <- actual,
          allowed = Map.get(@test_process_sync_ratchet, rel, %{sleep: 0, alive?: 0}),
          counts.sleep > allowed.sleep or counts.alive? > allowed.alive? do
        {rel, %{actual: counts, allowed: allowed}}
      end
      |> Enum.sort()

    assert regressions == [],
           "Do not add `Process.sleep` or `Process.alive?` in tests. Use `Process.monitor/1` + `assert_receive {:DOWN, ...}` for exit checks and `:sys.get_state/1` for message sync: #{inspect(regressions)}"

    assert actual == @test_process_sync_ratchet,
           "Test process sync ratchet changed; tighten @test_process_sync_ratchet to lock in removed Process.sleep/Process.alive? calls.\nExpected: #{inspect(@test_process_sync_ratchet)}\nActual: #{inspect(actual)}"
  end

  test "E4) Live-table index concurrency enforced on migrations >= #{@e4_min_timestamp}" do
    offenders =
      @migrations_root
      |> Path.join("*.exs")
      |> Path.wildcard()
      |> Enum.sort()
      |> Enum.filter(fn path ->
        path |> Path.basename() |> String.slice(0, 14) >= @e4_min_timestamp
      end)
      |> Enum.flat_map(fn path ->
        rel = Path.basename(path)

        case check_live_table_index_concurrency(File.read!(path)) do
          :ok -> []
          {:error, reasons} -> [{rel, reasons}]
        end
      end)

    assert offenders == [],
           "Live-table index migrations (>= #{@e4_min_timestamp}) must declare `@disable_ddl_transaction true` and pass `concurrently: true` to `create index`/`create unique_index`: #{inspect(offenders)}"
  end

  test "E10) ProviderCatalog.domain_error_code/1 and LlmGatewayProviders.catalog_error/1 error atom parity",
       %{lib_asts: lib_asts} do
    asts = Map.new(lib_asts)
    catalog_rel = "cgc_2046/llm_gateway/provider_catalog.ex"
    graphql_rel = "cgc_2046_web/graphql_schema/llm_gateway_providers.ex"

    catalog_ast =
      Map.get(asts, catalog_rel) ||
        flunk("Expected lib/#{catalog_rel} to exist in lib_asts")

    graphql_ast =
      Map.get(asts, graphql_rel) ||
        flunk("Expected lib/#{graphql_rel} to exist in lib_asts")

    catalog_atoms = extract_domain_error_code_atoms(catalog_ast)
    graphql_atoms = extract_catalog_error_case_atoms(graphql_ast)

    assert MapSet.size(catalog_atoms) > 0,
           "Expected literal atom clauses in lib/#{catalog_rel} `domain_error_code/1`"

    assert MapSet.size(graphql_atoms) > 0,
           "Expected literal atom clauses in lib/#{graphql_rel} `catalog_error/1`"

    missing_in_graphql =
      catalog_atoms
      |> MapSet.difference(graphql_atoms)
      |> MapSet.to_list()
      |> Enum.sort()

    extra_in_graphql =
      graphql_atoms
      |> MapSet.difference(catalog_atoms)
      |> MapSet.to_list()
      |> Enum.sort()

    assert missing_in_graphql == [],
           "ProviderCatalog.domain_error_code/1 defines error atoms missing from lib/#{graphql_rel} `catalog_error/1`: #{inspect(missing_in_graphql)}"

    assert extra_in_graphql == [],
           "lib/#{graphql_rel} `catalog_error/1` defines error atoms missing from lib/#{catalog_rel} `domain_error_code/1`: #{inspect(extra_in_graphql)}"
  end

  describe "E4) check_live_table_index_concurrency/1 unit tests" do
    test "rejects live-table create index without @disable_ddl_transaction or concurrently: true" do
      source = """
      defmodule Cgc2046.Repo.Migrations.BadLiveIndex do
        use Ecto.Migration

        def change do
          create index(:users, [:email])
        end
      end
      """

      assert {:error, violations} = check_live_table_index_concurrency(source)
      assert {:missing_disable_ddl_transaction, :users, :index} in violations
      assert {:missing_concurrently, :users, :index} in violations
    end

    test "rejects live-table create unique_index with concurrently: true when @disable_ddl_transaction is missing" do
      source = """
      defmodule Cgc2046.Repo.Migrations.BadMissingDisableDdl do
        use Ecto.Migration

        def up do
          create unique_index(:orders, [:out_trade_no], concurrently: true)
        end
      end
      """

      assert {:error, [{:missing_disable_ddl_transaction, :orders, :unique_index}]} =
               check_live_table_index_concurrency(source)
    end

    test "rejects live-table create_if_not_exists index when concurrently: true is missing" do
      source = """
      defmodule Cgc2046.Repo.Migrations.BadMissingConcurrently do
        use Ecto.Migration

        @disable_ddl_transaction true

        def up do
          create_if_not_exists index(:enrollments, [:status])
        end
      end
      """

      assert {:error, [{:missing_concurrently, :enrollments, :index}]} =
               check_live_table_index_concurrency(source)
    end

    test "allows concurrent live-table indexes when @disable_ddl_transaction true and concurrently: true are present" do
      source = """
      defmodule Cgc2046.Repo.Migrations.GoodLiveIndexes do
        use Ecto.Migration

        @disable_ddl_transaction true
        @disable_migration_lock true

        def up do
          create index(:users, [:email], concurrently: true)
          create_if_not_exists unique_index(:orders, [:code], name: :orders_code_idx, concurrently: true)
        end
      end
      """

      assert :ok == check_live_table_index_concurrency(source)
    end

    test "allows non-concurrent indexes on tables created in the same migration" do
      source = """
      defmodule Cgc2046.Repo.Migrations.GoodNewTableIndexes do
        use Ecto.Migration

        def change do
          create table(:fresh_items, primary_key: false) do
            add :id, :uuid, primary_key: true
            add :slug, :text, null: false
          end

          create index(:fresh_items, [:inserted_at])
          create unique_index(:fresh_items, [:slug])
        end
      end
      """

      assert :ok == check_live_table_index_concurrency(source)
    end

    test "fails closed on unparseable migration source" do
      assert {:error, [{:parse_error, _reason}]} =
               check_live_table_index_concurrency("defmodule Broken do\n  def up do\n")
    end
  end

  defp lib_asts do
    @lib_root
    |> Path.join("**/*.ex")
    |> Path.wildcard()
    |> Enum.sort()
    |> Enum.map(fn path ->
      {Path.relative_to(path, @lib_root), parse_ast!(path, @lib_root)}
    end)
  end

  defp test_asts do
    @test_root
    |> Path.join("**/*.{ex,exs}")
    |> Path.wildcard()
    |> Enum.sort()
    |> Enum.reject(&(Path.relative_to(&1, @test_root) == @self_rel_path))
    |> Enum.map(fn path ->
      {Path.relative_to(path, @test_root), parse_ast!(path, @test_root)}
    end)
  end

  defp parse_ast!(path, root) do
    case Code.string_to_quoted(File.read!(path)) do
      {:ok, ast} ->
        ast

      {:error, reason} ->
        flunk(
          "Source failed to parse; guard refuses to silently skip #{Path.relative_to(path, root)}: #{inspect(reason)}"
        )
    end
  end

  defp http_client_violations(rel, ast) do
    tesla_allowed? = MapSet.member?(@tesla_sdk_seam_allowlist, rel)

    {_ast, hits} =
      Macro.prewalk(ast, MapSet.new(), fn node, acc ->
        case forbidden_http_client_node(node, tesla_allowed?) do
          nil -> {node, acc}
          client -> {node, MapSet.put(acc, client)}
        end
      end)

    hits |> MapSet.to_list() |> Enum.sort()
  end

  defp forbidden_http_client_node(:httpoison, _tesla_allowed?), do: :httpoison
  defp forbidden_http_client_node(:httpc, _tesla_allowed?), do: :httpc
  defp forbidden_http_client_node(:tesla, false), do: :tesla
  defp forbidden_http_client_node(HTTPoison, _tesla_allowed?), do: HTTPoison
  defp forbidden_http_client_node(Tesla, false), do: Tesla

  defp forbidden_http_client_node({:__aliases__, _, [:HTTPoison | _]}, _tesla_allowed?),
    do: HTTPoison

  defp forbidden_http_client_node(
         {:__aliases__, _, [:"Elixir", :HTTPoison | _]},
         _tesla_allowed?
       ),
       do: HTTPoison

  defp forbidden_http_client_node({:__aliases__, _, [:Tesla | _]}, false), do: Tesla
  defp forbidden_http_client_node({:__aliases__, _, [:"Elixir", :Tesla | _]}, false), do: Tesla
  defp forbidden_http_client_node(_node, _tesla_allowed?), do: nil

  defp atom_safety_violations(ast) do
    {_ast, hits} =
      Macro.prewalk(ast, [], fn
        {:unsafe_to_atom?, val} = node, acc when val != false ->
          {node, [:unsafe_to_atom? | acc]}

        {{:., _, [{:__aliases__, _, mod}, :to_atom]}, _, _} = node, acc
        when mod in [[:String], [:"Elixir", :String]] ->
          {node, [:string_to_atom | acc]}

        {:apply, _, [{:__aliases__, _, mod}, :to_atom, _]} = node, acc
        when mod in [[:String], [:"Elixir", :String]] ->
          {node, [:string_to_atom | acc]}

        node, acc ->
          {node, acc}
      end)

    hits |> Enum.uniq() |> Enum.sort()
  end

  defp count_defmodules(ast) do
    {_ast, count} =
      Macro.prewalk(ast, 0, fn
        {:defmodule, _, _} = node, acc -> {node, acc + 1}
        node, acc -> {node, acc}
      end)

    count
  end

  defp public_is_predicates(ast) do
    {_ast, hits} =
      Macro.prewalk(ast, [], fn
        {:def, _, [{:when, _, [{name, _, args} | _]} | _]} = node, acc when is_atom(name) ->
          maybe_collect_is_predicate(node, name, args, acc)

        {:def, _, [{name, _, args} | _]} = node, acc when is_atom(name) ->
          maybe_collect_is_predicate(node, name, args, acc)

        node, acc ->
          {node, acc}
      end)

    hits |> Enum.uniq() |> Enum.sort()
  end

  defp maybe_collect_is_predicate(node, name, args, acc) do
    if String.starts_with?(Atom.to_string(name), "is_") do
      arity = if is_list(args), do: length(args), else: 0
      {node, [{name, arity} | acc]}
    else
      {node, acc}
    end
  end

  defp count_process_sync_calls(ast) do
    {_ast, counts} =
      Macro.prewalk(ast, %{sleep: 0, alive?: 0}, fn
        {{:., _, [{:__aliases__, _, mod}, :sleep]}, _, _} = node, acc
        when mod in [[:Process], [:"Elixir", :Process]] ->
          {node, Map.update!(acc, :sleep, &(&1 + 1))}

        {{:., _, [{:__aliases__, _, mod}, :alive?]}, _, _} = node, acc
        when mod in [[:Process], [:"Elixir", :Process]] ->
          {node, Map.update!(acc, :alive?, &(&1 + 1))}

        node, acc ->
          {node, acc}
      end)

    counts
  end

  defp check_live_table_index_concurrency(source) do
    case Code.string_to_quoted(source) do
      {:ok, ast} ->
        {disable_ddl_transaction?, created_tables, index_creations} = extract_migration_facts(ast)

        violations =
          for {index_fn, table_name, concurrently?} <- index_creations,
              not MapSet.member?(created_tables, to_string(table_name)),
              violation <-
                live_index_violations(
                  index_fn,
                  table_name,
                  disable_ddl_transaction?,
                  concurrently?
                ) do
            violation
          end

        if violations == [], do: :ok, else: {:error, violations}

      {:error, reason} ->
        {:error, [{:parse_error, reason}]}
    end
  end

  defp extract_migration_facts(ast) do
    initial = {false, MapSet.new(), []}

    {_ast, {disable_ddl?, created_tables, index_creations}} =
      Macro.prewalk(ast, initial, fn
        {:@, _, [{:disable_ddl_transaction, _, [true]}]} = node, {_d, tables, indexes} ->
          {node, {true, tables, indexes}}

        {create_fn, _, [{:table, _, [table_name | _]} | _]} = node, {d, tables, indexes}
        when create_fn in [:create, :create_if_not_exists] and
               (is_atom(table_name) or is_binary(table_name)) ->
          {node, {d, MapSet.put(tables, to_string(table_name)), indexes}}

        {create_fn, _, [{index_fn, _, index_args}]} = node, {d, tables, indexes}
        when create_fn in [:create, :create_if_not_exists] and
               index_fn in [:index, :unique_index] and is_list(index_args) ->
          case extract_index_call(index_fn, index_args) do
            nil -> {node, {d, tables, indexes}}
            entry -> {node, {d, tables, [entry | indexes]}}
          end

        node, acc ->
          {node, acc}
      end)

    {disable_ddl?, created_tables, Enum.reverse(index_creations)}
  end

  defp extract_index_call(index_fn, [table_name, _columns])
       when is_atom(table_name) or is_binary(table_name) do
    {index_fn, table_name, false}
  end

  defp extract_index_call(index_fn, [table_name, _columns, opts])
       when (is_atom(table_name) or is_binary(table_name)) and is_list(opts) do
    {index_fn, table_name, Keyword.get(opts, :concurrently) == true}
  end

  defp extract_index_call(_index_fn, _args), do: nil

  defp live_index_violations(index_fn, table_name, disable_ddl_transaction?, concurrently?) do
    []
    |> then(fn acc ->
      if disable_ddl_transaction?,
        do: acc,
        else: [{:missing_disable_ddl_transaction, table_name, index_fn} | acc]
    end)
    |> then(fn acc ->
      if concurrently?, do: acc, else: [{:missing_concurrently, table_name, index_fn} | acc]
    end)
    |> Enum.reverse()
  end

  defp extract_domain_error_code_atoms(ast) do
    {_ast, atoms} =
      Macro.prewalk(ast, MapSet.new(), fn
        {:defp, _, [{:domain_error_code, _, [atom]} | _]} = node, acc
        when is_atom(atom) and atom not in [nil, true, false] ->
          {node, MapSet.put(acc, atom)}

        {:defp, _, [{:when, _, [{:domain_error_code, _, [atom]} | _]} | _]} = node, acc
        when is_atom(atom) and atom not in [nil, true, false] ->
          {node, MapSet.put(acc, atom)}

        node, acc ->
          {node, acc}
      end)

    atoms
  end

  defp extract_catalog_error_case_atoms(ast) do
    {_ast, atoms} =
      Macro.prewalk(ast, MapSet.new(), fn
        {:defp, _, [{:catalog_error, _, [_arg]}, [do: body]]} = node, acc ->
          {node, MapSet.union(acc, collect_case_clause_atoms(body))}

        node, acc ->
          {node, acc}
      end)

    atoms
  end

  defp collect_case_clause_atoms(body) do
    {_ast, atoms} =
      Macro.prewalk(body, MapSet.new(), fn
        {:case, _, [_expr, [do: clauses]]} = node, acc when is_list(clauses) ->
          found =
            Enum.reduce(clauses, acc, fn
              {:->, _, [[atom], _rhs]}, set
              when is_atom(atom) and atom not in [nil, true, false] ->
                MapSet.put(set, atom)

              _other, set ->
                set
            end)

          {node, found}

        node, acc ->
          {node, acc}
      end)

    atoms
  end
end

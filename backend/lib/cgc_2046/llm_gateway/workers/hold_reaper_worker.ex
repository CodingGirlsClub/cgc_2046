defmodule Cgc2046.LlmGateway.Workers.HoldReaperWorker do
  @moduledoc """
  Releases abandoned per-request holds whose `expires_at` passed without a
  settlement (killed request process / BEAM restart). Locks wallets before
  holds, matching `settle_usage/4`'s wallet -> hold order.
  """

  use Oban.Worker, queue: :maintenance, max_attempts: 3

  alias Cgc2046.Repo

  @impl Oban.Worker
  def perform(_job) do
    now = DateTime.utc_now()

    wallet_ids =
      Repo.query!(
        """
        SELECT DISTINCT wallet_id
        FROM llm_wallet_holds
        WHERE status = 'active' AND expires_at <= $1
        """,
        [now]
      ).rows
      |> Enum.map(fn [wallet_id] -> wallet_id end)
      |> Enum.sort()

    Enum.each(wallet_ids, fn wallet_id_bin ->
      Repo.transaction(fn ->
        case Repo.query!(
               "SELECT id FROM llm_wallets WHERE id = $1 FOR UPDATE SKIP LOCKED",
               [wallet_id_bin]
             ).rows do
          [[_id]] ->
            reap_wallet_holds!(wallet_id_bin, now)

          [] ->
            :skipped
        end
      end)
    end)

    :ok
  end

  defp reap_wallet_holds!(wallet_id_bin, now) do
    %{rows: [[reaped_count]]} =
      Repo.query!(
        """
        WITH deleted AS (
          DELETE FROM llm_wallet_holds
          WHERE wallet_id = $1
            AND status = 'active'
            AND expires_at <= $2
          RETURNING hold_mc
        ),
        agg AS (
          SELECT COUNT(*)::bigint AS cnt, COALESCE(SUM(hold_mc), 0)::bigint AS total_mc
          FROM deleted
        ),
        updated AS (
          UPDATE llm_wallets
          SET held_mc = GREATEST(0, held_mc - agg.total_mc), updated_at = $3
          FROM agg
          WHERE llm_wallets.id = $1 AND agg.cnt > 0
        )
        SELECT cnt FROM agg
        """,
        [wallet_id_bin, now, now]
      )

    reaped_count
  end
end

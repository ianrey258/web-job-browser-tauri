import { invoke } from "@tauri-apps/api/core";

export type Activity = {
  id: number;
  at: string;
  kind: string;
  site: string | null;
  /** One line, already written for a reader. */
  summary: string;
  /** The full report, for the expanded view. */
  detail_json: string | null;
  /** False when the run failed or was blocked. */
  ok: boolean;
};

export const activityRecent = (limit?: number) =>
  invoke<Activity[]>("activity_recent", { limit: limit ?? null });
export const activityClear = () => invoke<number>("activity_clear");

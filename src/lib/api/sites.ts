import { invoke } from "@tauri-apps/api/core";

/**
 * Site metadata comes from Rust so the adapters stay the single source of
 * truth — the frontend keeps no copy of URLs or site ids.
 */
export type SiteInfo = {
  id: string;
  name: string;
  home_url: string;
  login_url: string;
  has_adapter: boolean;
};

export const sitesList = () => invoke<SiteInfo[]>("sites_list");

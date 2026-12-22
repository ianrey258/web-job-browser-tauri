import { invoke } from "@tauri-apps/api/core";

export type BrowserStatus = {
  running: boolean;
  binary_path: string | null;
  product: string | null;
  protocol_version: string | null;
  user_agent: string | null;
  ws_url: string | null;
};

export type TabInfo = {
  id: string;
  url: string;
  title: string;
};

export const browserLaunch = () => invoke<BrowserStatus>("browser_launch");
export const browserStatus = () => invoke<BrowserStatus>("browser_status");
export const browserShutdown = () => invoke<void>("browser_shutdown");
export const browserSetPath = (path: string | null) =>
  invoke<void>("browser_set_path", { path });

/**
 * Sign-in handoff. Google refuses to sign in to a browser that reports
 * `navigator.webdriver`, which every Chrome with a debugging port does — so
 * sign-ins happen in a plain window, and the app reattaches afterwards.
 */
export const browserBeginSignIn = (url: string) =>
  invoke<void>("browser_begin_sign_in", { url });
export const browserFinishSignIn = () =>
  invoke<BrowserStatus>("browser_finish_sign_in");
export const browserSignInPending = () =>
  invoke<boolean>("browser_sign_in_pending");

export const tabsList = () => invoke<TabInfo[]>("tabs_list");
export const tabOpen = (url: string) => invoke<TabInfo>("tab_open", { url });
export const tabActivate = (id: string) => invoke<void>("tab_activate", { id });

/** Commands reject with the Rust error's Display string. */
export function errorMessage(err: unknown): string {
  if (typeof err === "string") return err;
  if (err instanceof Error) return err.message;
  return String(err);
}

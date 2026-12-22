import { invoke } from "@tauri-apps/api/core";

export type Proposal = {
  field: string;
  /** What the field is supposed to match, so you can judge the proposal. */
  hint: string;
  current: string;
  /** How many elements the current selector finds on this page. */
  current_matches: number;
  proposed: string | null;
  /** How many the proposal finds. Measured here, not claimed by the model. */
  proposed_matches: number;
  /** Set when the proposal would not even compile as CSS. */
  rejected: string | null;
};

export type RepairReport = {
  site: string;
  /** False for an adapter with no CSS selectors, like Indeed. */
  supported: boolean;
  proposals: Proposal[];
  input_tokens: number;
  output_tokens: number;
  cost_usd: number | null;
  cost_unknown: boolean;
};

export type SelectorOverride = {
  id: number;
  site: string;
  field: string;
  selector: string;
  replaced: string;
  verified_matches: number;
  created_at: string;
};

export const selectorsDiagnose = (site: string) =>
  invoke<RepairReport>("selectors_diagnose", { site });
export const selectorsApply = (
  site: string,
  field: string,
  selector: string,
  replaced: string,
  verifiedMatches: number,
) =>
  invoke<void>("selectors_apply", {
    site,
    field,
    selector,
    replaced,
    verifiedMatches,
  });
export const selectorsRevert = (site: string, field: string) =>
  invoke<boolean>("selectors_revert", { site, field });
export const selectorsList = (site: string) =>
  invoke<SelectorOverride[]>("selectors_list", { site });

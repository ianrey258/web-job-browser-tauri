import { invoke } from "@tauri-apps/api/core";

export type Provider = "anthropic" | "openai" | "claude_code";

export type SettingsView = {
  provider: Provider;
  model: string;
  openai_model: string;
  openai_base_url: string;
  claude_code_model: string;
  /** Empty means the app should find the CLI itself. */
  claude_code_path: string;
  /** Where the app found `claude`, or null when it could not. */
  claude_code_found: string | null;
  browser_path: string | null;
  anthropic_key_set: boolean;
  openai_key_set: boolean;
  keychain_available: boolean;
};

export type ConnectionCheck = {
  ok: boolean;
  provider: Provider;
  configured_model: string;
  available_models: string[];
  configured_model_available: boolean;
};

export type Profile = {
  id: number;
  name: string;
  is_active: number;
  created_at: string;
  updated_at: string;
};

export type ProfileSource = {
  id: number;
  profile_id: number;
  kind: "url" | "text" | "file";
  label: string;
  location: string | null;
  extracted_text: string | null;
  extracted_at: string | null;
  created_at: string;
};

export type NewProfileSource = {
  kind: "url" | "text" | "file";
  label: string;
  location: string | null;
  extracted_text: string | null;
};

export type TemplateQuestion = {
  id: number;
  key: string;
  question_text: string;
  answer: string;
  field_type: string;
  site_scope: string | null;
  use_count: number;
  created_at: string;
  updated_at: string;
};

export type NewTemplateQuestion = {
  question_text: string;
  answer: string;
  field_type: string;
  site_scope: string | null;
};

export type AppDocument = {
  id: number;
  label: string;
  path: string;
  mime: string | null;
  size_bytes: number | null;
  is_default_resume: number;
  created_at: string;
};

// Settings
export const settingsGet = () => invoke<SettingsView>("settings_get");
export const settingsSetProvider = (provider: Provider) =>
  invoke<void>("settings_set_provider", { provider });
export const settingsSetModel = (provider: Provider, model: string) =>
  invoke<void>("settings_set_model", { provider, model });
export const settingsSetClaudeCodePath = (path: string) =>
  invoke<void>("settings_set_claude_code_path", { path });
export const settingsSetOpenaiBaseUrl = (url: string) =>
  invoke<void>("settings_set_openai_base_url", { url });
export const settingsSetBrowserPath = (path: string | null) =>
  invoke<void>("settings_set_browser_path", { path });
export const settingsSetApiKey = (provider: Provider, key: string) =>
  invoke<void>("settings_set_api_key", { provider, key });
export const settingsClearApiKey = (provider: Provider) =>
  invoke<void>("settings_clear_api_key", { provider });
export const settingsTestConnection = () =>
  invoke<ConnectionCheck>("settings_test_connection");

// Profile
export const profileList = () => invoke<Profile[]>("profile_list");
export const profileActive = () => invoke<Profile | null>("profile_active");
export const profileCreate = (name: string) =>
  invoke<Profile>("profile_create", { name });
export const profileSetActive = (id: number) =>
  invoke<void>("profile_set_active", { id });
export const profileDelete = (id: number) => invoke<void>("profile_delete", { id });
export const profileSources = () => invoke<ProfileSource[]>("profile_sources");
export const profileAddSource = (source: NewProfileSource) =>
  invoke<ProfileSource>("profile_add_source", { source });
export const profileDeleteSource = (id: number) =>
  invoke<void>("profile_delete_source", { id });

// Template questions
export const questionsList = () => invoke<TemplateQuestion[]>("questions_list");
export const questionsUpsert = (question: NewTemplateQuestion) =>
  invoke<TemplateQuestion>("questions_upsert", { question });
export const questionsDelete = (id: number) =>
  invoke<void>("questions_delete", { id });

// Documents
export const documentsList = () => invoke<AppDocument[]>("documents_list");
export const documentsAdd = (label: string, path: string) =>
  invoke<AppDocument>("documents_add", { label, path });
export const documentsSetDefaultResume = (id: number) =>
  invoke<void>("documents_set_default_resume", { id });
export const documentsDelete = (id: number) =>
  invoke<void>("documents_delete", { id });

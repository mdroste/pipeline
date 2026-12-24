import { invoke } from "@tauri-apps/api/core";
import type {
  WorkspaceAccountState,
  WorkspaceModelCatalog,
} from "./workbench/runtimeTypes";
export interface AccountStatus {
  account: WorkspaceAccountState;
  epoch: number;
  version: string;
  loginInProgress: boolean;
  pendingLogin?: { loginId: string; epoch: number } | null;
  existingAccounts?: Array<{
    source: string;
    label: string;
    email: string | null;
  }>;
  /** An earlier version's sign-in is still here and can't be used. */
  signInAgain?: boolean;
  /** The first-use notes this account has seen. */
  seen?: string[];
  error?: string | null;
  /** Why the last sign-in failed. The account in use may be fine. */
  signInError?: string | null;
}

/** Where ChatGPT shows usage and lets people limit each connected app. */
export const CHATGPT_USAGE_URL = "https://chatgpt.com/settings/usage";

/** `unsupportedAccountType` of a sign-in that left plan use off. */
export const PLAN_USE_OFF = "plan_use_off";

export const chatgptAccountClient = {
  status: () => invoke<AccountStatus>("chatgpt_account_status"),
  selectExisting: (args: { source: string }) =>
    invoke<unknown>("chatgpt_select_existing_account", args),
  /** Signs in to the account used last, or to another one. */
  loginStart: (another = false) =>
    invoke<unknown>("chatgpt_login_start", { another }),
  loginCancel: (args: { loginId?: string; epoch?: number }) =>
    invoke<unknown>("chatgpt_login_cancel", args),
  logout: () => invoke<unknown>("chatgpt_logout"),
  models: () => invoke<WorkspaceModelCatalog>("chatgpt_model_catalog"),
  noteSeen: (note: "welcome" | "automations") =>
    invoke<void>("chatgpt_note_seen", { note }),
};

export interface Notification {
  id: number;
  message: string;
  kind: "error" | "success" | "info";
  action?: { label: string; run: () => void };
}
export interface SavedNotification extends Notification {
  active: boolean;
  occurrences: number;
}
export interface NotificationState {
  items: SavedNotification[];
  visible: number[];
}
export type NotificationAction =
  | { type: "add"; toast: Notification }
  | { type: "hide" | "dismiss"; id: number }
  | { type: "clear" };
export const persistentNotification = (item: Notification) =>
  item.kind === "error" || !!item.action;
export function notificationReducer(
  state: NotificationState,
  action: NotificationAction,
): NotificationState {
  if (action.type === "add") {
    const same = state.items.find(
      (item) =>
        item.active &&
        item.message === action.toast.message &&
        item.kind === action.toast.kind &&
        item.action?.label === action.toast.action?.label &&
        item.action?.run === action.toast.action?.run,
    );
    const item: SavedNotification = {
      ...action.toast,
      id: same?.id ?? action.toast.id,
      active: true,
      occurrences: (same?.occurrences ?? 0) + 1,
    };
    const rest = state.items.filter((old) => old.id !== item.id);
    let ordinary = 0;
    return {
      items: [item, ...rest].filter(
        (old) => (old.active && persistentNotification(old)) || ordinary++ < 50,
      ),
      visible: [...state.visible.filter((id) => id !== item.id), item.id].slice(
        -4,
      ),
    };
  }
  if (action.type === "clear")
    return {
      ...state,
      items: state.items.filter(
        (item) => item.active && persistentNotification(item),
      ),
      visible: state.visible.filter((id) =>
        state.items.some(
          (item) =>
            item.id === id && item.active && persistentNotification(item),
        ),
      ),
    };
  return {
    items:
      action.type === "hide"
        ? state.items
        : state.items.map((item) =>
            item.id === action.id
              ? { ...item, active: false, action: undefined }
              : item,
          ),
    visible: state.visible.filter((id) => id !== action.id),
  };
}

import { describe, expect, it } from "vitest";
import { commandForKey } from "./useAppShortcuts";
import {
  comboAria,
  comboLabel,
  shortcutKeys,
  shortcutLabel,
} from "./shortcuts";

const key = (
  value: string,
  modifiers: Partial<
    Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>
  > = {},
) => ({
  key: value,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...modifiers,
});

describe("shortcut labels", () => {
  it("draws ⌘ keys on macOS and Ctrl+ keys elsewhere", () => {
    expect(shortcutLabel(shortcutKeys(true).search, true)).toBe("⌘K");
    expect(shortcutLabel(shortcutKeys(false).search, false)).toBe("Ctrl+K");
    expect(shortcutLabel(shortcutKeys(true).toggleSidebar, true)).toBe("⌃⌘S");
    expect(shortcutLabel(shortcutKeys(false).toggleSidebar, false)).toBe(
      "Ctrl+Alt+S",
    );
    expect(shortcutLabel(shortcutKeys(false).back, false)).toBe("Alt+←");
    expect(shortcutLabel(shortcutKeys(true).settings, true)).toBe("⌘,");
    expect(shortcutLabel(shortcutKeys(true).previousFile, true)).toBe("⌃⌘←");
    expect(shortcutLabel(shortcutKeys(false).nextFile, false)).toBe("Alt+→");
  });
});

describe("commandForKey", () => {
  it("reads the platform’s modifier for New conversation and Settings", () => {
    expect(commandForKey(key("n", { metaKey: true }), true)).toBe(
      "newConversation",
    );
    expect(commandForKey(key("n", { ctrlKey: true }), true)).toBeNull();
    expect(commandForKey(key("n", { ctrlKey: true }), false)).toBe(
      "newConversation",
    );
    expect(commandForKey(key(",", { ctrlKey: true }), false)).toBe("settings");
    expect(
      commandForKey(key("N", { ctrlKey: true, shiftKey: true }), false),
    ).toBeNull();
  });

  it("closes a tab with ⌘W on macOS and Ctrl+W elsewhere", () => {
    expect(commandForKey(key("w", { metaKey: true }), true)).toBe("closeTab");
    expect(commandForKey(key("w", { ctrlKey: true }), false)).toBe("closeTab");
    // ⇧⌘W is Close Window in the menu, and ⌃W deletes a word in macOS fields.
    expect(
      commandForKey(key("w", { metaKey: true, shiftKey: true }), true),
    ).toBeNull();
    expect(commandForKey(key("w", { ctrlKey: true }), true)).toBeNull();
  });

  it("keeps Search on either modifier and leaves Shift+Mod+K to editors", () => {
    expect(commandForKey(key("k", { ctrlKey: true }), true)).toBe("search");
    expect(commandForKey(key("k", { metaKey: true }), false)).toBe("search");
    expect(
      commandForKey(key("k", { metaKey: true, shiftKey: true }), true),
    ).toBeNull();
  });

  it("toggles the sidebar with Ctrl+Alt+S outside macOS, but not with AltGr", () => {
    expect(
      commandForKey(key("s", { ctrlKey: true, altKey: true }), false),
    ).toBe("toggleSidebar");
    // The macOS View menu owns ⌃⌘S.
    expect(
      commandForKey(key("s", { ctrlKey: true, altKey: true }), true),
    ).toBeNull();
    expect(
      commandForKey(
        {
          ...key("s", { ctrlKey: true, altKey: true }),
          getModifierState: (name: string) => name === "AltGraph",
        },
        false,
      ),
    ).toBeNull();
  });
});

describe("key combinations", () => {
  it("orders modifiers the platform’s way and names them for assistive technology", () => {
    expect(comboLabel(["mod", "shift", "enter"], true)).toBe("⇧⌘↩");
    expect(comboLabel(["mod", "shift", "enter"], false)).toBe(
      "Ctrl+Shift+Enter",
    );
    expect(comboLabel(["mod", "F"], true)).toBe("⌘F");
    expect(comboAria(["mod", "shift", "enter"], true)).toBe("Meta+Shift+Enter");
    expect(comboAria(["mod", "enter"], false)).toBe("Control+Enter");
  });

  it("opens Keyboard shortcuts with Mod+/, even when the layout needs Shift", () => {
    expect(commandForKey(key("/", { metaKey: true }), true)).toBe("shortcuts");
    expect(commandForKey(key("/", { ctrlKey: true }), false)).toBe("shortcuts");
    expect(
      commandForKey(key("/", { ctrlKey: true, shiftKey: true }), false),
    ).toBe("shortcuts");
    expect(commandForKey(key("/", { ctrlKey: true }), true)).toBeNull();
    expect(shortcutLabel(shortcutKeys(false).shortcuts, false)).toBe("Ctrl+/");
  });
});

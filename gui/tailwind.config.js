const adaptiveNeutral = Object.fromEntries(
  [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950].map((shade) => [
    shade,
    `rgb(var(--color-neutral-${shade}) / <alpha-value>)`,
  ]),
);

const adaptiveAccent = {
  50: "rgb(var(--color-accent-50) / <alpha-value>)",
  100: "rgb(var(--color-accent-100) / <alpha-value>)",
  200: "rgb(var(--color-accent-200) / <alpha-value>)",
  300: "rgb(var(--color-accent-300) / <alpha-value>)",
  400: "rgb(var(--color-accent-400) / <alpha-value>)",
  500: "rgb(var(--color-accent-500) / <alpha-value>)",
  600: "rgb(var(--color-accent-600) / <alpha-value>)",
  700: "rgb(var(--color-accent-700) / <alpha-value>)",
  800: "rgb(var(--color-accent-800) / <alpha-value>)",
  900: "rgb(var(--color-accent-900) / <alpha-value>)",
  950: "rgb(var(--color-accent-950) / <alpha-value>)",
};

/** @type {import('tailwindcss').Config} */
export default {
  darkMode: "class",
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  theme: {
    extend: {
      // Existing gray/neutral utilities follow the selected palette. Default
      // keeps exactly the original neutral scale in both appearances.
      colors: {
        gray: adaptiveNeutral,
        neutral: adaptiveNeutral,
        blue: adaptiveAccent,
        // Semantic tokens from App.css. Theme switching happens in the
        // variables, so these need no dark: variant.
        surface: "var(--ui-surface)",
        raised: "var(--ui-raised)",
        sunken: "var(--ui-sunken)",
        line: "var(--ui-border)",
        "line-strong": "var(--ui-border-strong)",
        ink: "var(--ui-text)",
        "ink-muted": "var(--ui-muted)",
        accent: "var(--ui-accent)",
        "accent-soft": "var(--ui-accent-soft)",
        inverse: "var(--ui-inverse)",
        "on-inverse": "var(--ui-on-inverse)",
        danger: "var(--ui-danger)",
        "danger-soft": "var(--ui-danger-soft)",
        success: "var(--ui-success)",
        "success-soft": "var(--ui-success-soft)",
        running: "var(--ui-running)",
        "running-soft": "var(--ui-running-soft)",
        selection: "var(--ui-selection)",
        "selection-soft": "var(--ui-selection-soft)",
        "selection-indicator": "var(--ui-selection-indicator)",
        warning: "var(--ui-warning)",
        "warning-soft": "var(--ui-warning-soft)",
        scrim: "var(--ui-scrim)",
        ground: "var(--ui-ground)",
        hover: "var(--ui-hover)",
        "hover-strong": "var(--ui-hover-strong)",
        mark: "var(--ui-mark)",
        "diff-add": "var(--ui-diff-add)",
        "diff-del": "var(--ui-diff-del)",
        active: "var(--ui-active)",
        // Outline of a text field or select (3:1); not for dividers.
        "line-control": "var(--ui-control-border)",
      },
      backgroundColor: {
        white: "rgb(var(--color-white) / <alpha-value>)",
      },
      // Borders, dividers and rules without a color class follow the theme.
      // Tailwind's own default (gray-200) stays light in dark mode.
      borderColor: {
        DEFAULT: "var(--ui-border)",
      },
      // Tailwind's own radius names land on the four tokens in App.css, so
      // rounded, rounded-lg and rounded-xl converge without a rewrite:
      // DEFAULT/sm -> xs (4px), md -> sm (6px), lg/xl -> md (10px),
      // 2xl -> lg (16px).
      borderRadius: {
        DEFAULT: "var(--ui-radius-xs)",
        sm: "var(--ui-radius-xs)",
        md: "var(--ui-radius-sm)",
        lg: "var(--ui-radius-md)",
        xl: "var(--ui-radius-md)",
        "2xl": "var(--ui-radius-lg)",
        "ui-xs": "var(--ui-radius-xs)",
        "ui-sm": "var(--ui-radius-sm)",
        "ui-md": "var(--ui-radius-md)",
        "ui-lg": "var(--ui-radius-lg)",
      },
      boxShadow: {
        "ui-1": "var(--ui-shadow-1)",
        "ui-2": "var(--ui-shadow-2)",
        "ui-3": "var(--ui-shadow-3)",
      },
      // The stacking scale from App.css, as z-ui-dialog, z-ui-popover, ...
      zIndex: Object.fromEntries(
        [
          "raised",
          "sticky",
          "pane-overlay",
          "dialog",
          "popover",
          "toast",
          "tooltip",
          "window",
        ].map((layer) => [`ui-${layer}`, `var(--ui-z-${layer})`]),
      ),
      // The type ramp from App.css. Tailwind's size names on the ramp read
      // the same tokens (xs = meta, sm = body, base = title, xl = display,
      // 2xl = page) and keep their own line heights; text-lg is off the ramp.
      fontSize: {
        xs: ["var(--ui-text-meta)", "1rem"],
        sm: ["var(--ui-text-body)", "1.25rem"],
        base: ["var(--ui-text-title)", "1.5rem"],
        xl: ["var(--ui-text-display)", "1.75rem"],
        "2xl": ["var(--ui-text-page)", "2rem"],
        "ui-meta": ["var(--ui-text-meta)", "1rem"],
        "ui-label": ["var(--ui-text-label)", "1.125rem"],
        "ui-body": ["var(--ui-text-body)", "1.375rem"],
        "ui-title": ["var(--ui-text-title)", "1.5rem"],
        "ui-display": ["var(--ui-text-display)", "1.75rem"],
        "ui-page": ["var(--ui-text-page)", "var(--ui-leading-tight)"],
      },
      // Four line heights; leading-snug and leading-relaxed move to 1.4 and
      // 1.65 from Tailwind's 1.375 and 1.625.
      lineHeight: {
        tight: "var(--ui-leading-tight)",
        snug: "var(--ui-leading-snug)",
        normal: "var(--ui-leading-normal)",
        relaxed: "var(--ui-leading-relaxed)",
      },
      // tracking-ui-label is the letter spacing of every uppercase label.
      letterSpacing: {
        "ui-label": "var(--ui-tracking-label)",
        "ui-title": "var(--ui-tracking-title)",
        "ui-page": "var(--ui-tracking-page)",
      },
      keyframes: {
        "ui-pop": {
          from: { opacity: "0", transform: "scale(0.97)" },
          to: { opacity: "1", transform: "scale(1)" },
        },
        "ui-sheet": {
          from: { opacity: "0", transform: "translateX(16px)" },
          to: { opacity: "1", transform: "translateX(0)" },
        },
        "ui-shimmer": {
          from: { backgroundPosition: "200% 0" },
          to: { backgroundPosition: "-200% 0" },
        },
        // Loading indicators fade in after their delay (ui/Spinner,
        // ui/Skeleton); "both" keeps them invisible until then.
        "ui-reveal": {
          from: { opacity: "0" },
          to: { opacity: "1" },
        },
      },
      animation: {
        "ui-pop": "ui-pop 120ms ease-out",
        "ui-sheet": "ui-sheet 160ms ease-out",
        "ui-shimmer": "ui-shimmer 1.6s linear infinite",
        "ui-reveal": "ui-reveal 150ms ease-out both",
      },
      fontFamily: {
        sans: ["var(--ui-font-sans)", "system-ui", "sans-serif"],
        // System monospace faces from ui/typefaces.css; none is bundled.
        mono: ["var(--ui-font-mono)"],
      },
    },
  },
  plugins: [],
};

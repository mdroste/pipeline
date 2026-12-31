// The Ask palette's rows: the typed question, suggestions, places to jump to
// and recipes; or, while an `@` mention is being typed, the matching mentions.

import type { ResearchRecipe } from "../workbench/releaseTypes";
import { matchMentions, type Mention, type Suggestion } from "./suggest";

export type AskEntry =
  | { kind: "ask"; id: "ask"; group: "Ask"; label: string; hint: string }
  | {
      kind: "suggestion";
      id: string;
      group: "Suggested";
      label: string;
      hint: string;
      suggestion: Suggestion;
    }
  | {
      kind: "mention";
      id: string;
      group: "Mention" | "Jump to";
      label: string;
      hint: string;
      mention: Mention;
    }
  | {
      kind: "recipe";
      id: string;
      group: "Guided tasks";
      label: string;
      hint: string;
      recipe: ResearchRecipe;
    };

const MAX_JUMPS = 6;
const MAX_RECIPES = 4;

/** The `@` mention being typed at the end of `text`, if any. */
export function typedMention(
  text: string,
): { query: string; start: number } | null {
  const match = /(^|\s)@([^@\n]*)$/.exec(text);
  if (!match) return null;
  return { query: match[2], start: match.index + match[1].length };
}

const matches = (query: string, ...texts: string[]) => {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const text = texts.join(" ").toLowerCase();
  return words.every((word) => text.includes(word));
};

export function askEntries({
  text,
  suggestions,
  mentions,
  recipes,
}: {
  text: string;
  suggestions: Suggestion[];
  mentions: Mention[];
  recipes: ResearchRecipe[];
}): AskEntry[] {
  const typed = typedMention(text);
  if (typed)
    return matchMentions(mentions, typed.query)
      .slice(0, 12)
      .map((mention) => ({
        kind: "mention",
        id: `mention:${mention.id}`,
        group: "Mention",
        label: mention.label,
        hint: mention.hint,
        mention,
      }));
  const query = text.trim();
  const entries: AskEntry[] = [];
  if (query)
    entries.push({
      kind: "ask",
      id: "ask",
      group: "Ask",
      label: query,
      hint: "Ask in a new conversation",
    });
  for (const suggestion of suggestions)
    if (!query || matches(query, suggestion.title))
      entries.push({
        kind: "suggestion",
        id: `suggestion:${suggestion.id}`,
        group: "Suggested",
        label: suggestion.title,
        hint: "Draft this question",
        suggestion,
      });
  if (query)
    for (const mention of matchMentions(mentions, query).slice(0, MAX_JUMPS))
      entries.push({
        kind: "mention",
        id: `jump:${mention.id}`,
        group: "Jump to",
        label: mention.label,
        hint: mention.hint,
        mention,
      });
  for (const recipe of recipes
    .filter((item) => !query || matches(query, item.name, item.description))
    .slice(0, MAX_RECIPES))
    entries.push({
      kind: "recipe",
      id: `recipe:${recipe.id}`,
      group: "Guided tasks",
      label: recipe.name,
      hint: recipe.description,
      recipe,
    });
  return entries;
}

/** The text with the `@` mention being typed taken out. */
export function withoutTypedMention(text: string): string {
  const typed = typedMention(text);
  return typed ? text.slice(0, typed.start) : text;
}

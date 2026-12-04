// The size of the chat's text, kept in this client's localStorage: a choice
// of this screen, such as an external monitor.
import { t } from "ttag";

const KEY = "session-chat-font-size";
export const DEFAULT_CHAT_FONT_SIZE = "medium";

/** The sizes to choose from, each with the scale of the chat's text. */
export function chatFontSizes() {
  return [
    { value: "small", label: t`Small`, scale: 0.9 },
    { value: "medium", label: t`Medium`, scale: 1 },
    { value: "large", label: t`Large`, scale: 1.2 },
    { value: "extra_large", label: t`Extra large`, scale: 1.45 },
  ];
}

export function loadChatFontSize() {
  try {
    const value = window.localStorage.getItem(KEY);
    return chatFontSizes().some((size) => size.value === value) ? value : DEFAULT_CHAT_FONT_SIZE;
  } catch {
    return DEFAULT_CHAT_FONT_SIZE;
  }
}

export function saveChatFontSize(value) {
  try {
    window.localStorage.setItem(KEY, value);
  } catch {
    // Keeping the size is a convenience only.
  }
}

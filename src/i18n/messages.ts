import type { fr } from "./fr";

export type MessageKey = keyof typeof fr;
export type MessageParams = Record<string, string | number>;
export type Translator = (key: MessageKey, params?: MessageParams) => string;

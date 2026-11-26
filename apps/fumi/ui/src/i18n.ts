// 表示文（Fluent）。エラー応答の error.data.message_id はここのキー（詳細設計書 13.4）
import { FluentBundle, FluentResource } from "@fluent/bundle";
import ja from "./locales/ja.ftl";
import en from "./locales/en.ftl";

const sources: Record<string, string> = { ja, en };
let bundle = make("ja");

function make(lang: string): FluentBundle {
  const b = new FluentBundle(lang, { useIsolating: false });
  b.addResource(new FluentResource(sources[lang] ?? sources.ja));
  return b;
}

export function setLang(lang: string) {
  bundle = make(sources[lang] ? lang : "ja");
  document.documentElement.lang = bundle.locales[0];
}

export function t(id: string, args?: Record<string, string | number>): string {
  const m = bundle.getMessage(id);
  if (!m || !m.value) return id;
  return bundle.formatPattern(m.value, args);
}

/** エラーの表示文。キーがなければ汎用の文に本文を添える */
export function errorText(e: any): string {
  const id: string | undefined = e?.messageId;
  if (id && bundle.hasMessage(id)) return t(id);
  return t("error-generic", { message: String(e?.message ?? e) });
}

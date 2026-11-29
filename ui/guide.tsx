// Developer / modding guide: read it here or save it as one .md file to hand to
// a person or an AI. The text comes from the core (docs/DEVELOPER-GUIDE.md).
import { useEffect, useState, type ReactNode } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { BookOpen, Download } from "lucide-react";
import { api } from "./api";
import { t } from "./i18n";

/** Inline Markdown: `code` and **bold** only (rendered as elements, never as HTML). */
function inline(text: string): ReactNode[] {
  return text.split(/(`[^`]+`|\*\*[^*]+\*\*)/g).filter(Boolean).map((part, i) =>
    part.startsWith("`") ? <code key={i}>{part.slice(1, -1)}</code>
      : part.startsWith("**") ? <b key={i}>{part.slice(2, -2)}</b>
      : part);
}

/** A small Markdown reader for this guide: headings, code blocks, tables, lists, quotes, paragraphs. */
export function Markdown({ text }: { text: string }) {
  const lines = text.split("\n");
  const out: ReactNode[] = [];
  let i = 0;
  while (i < lines.length) {
    const l = lines[i];
    const key = out.length;
    if (l.startsWith("```")) {
      const body: string[] = [];
      for (i++; i < lines.length && !lines[i].startsWith("```"); i++) body.push(lines[i]);
      i++;
      out.push(<pre key={key} className="md-code"><code>{body.join("\n")}</code></pre>);
    } else if (/^#{1,4} /.test(l)) {
      const level = l.indexOf(" ");
      const content = inline(l.slice(level + 1));
      out.push(level === 1 ? <h2 key={key}>{content}</h2> : level === 2 ? <h3 key={key}>{content}</h3> : <h4 key={key}>{content}</h4>);
      i++;
    } else if (l.startsWith("|")) {
      const rows: string[][] = [];
      for (; i < lines.length && lines[i].startsWith("|"); i++) {
        if (/^\|[\s|:-]+\|$/.test(lines[i])) continue; // the --- separator row
        rows.push(lines[i].slice(1, -1).split("|").map((c) => c.trim()));
      }
      out.push(
        <table key={key} className="tbl md-table">
          <thead><tr>{rows[0].map((c, j) => <th key={j}>{inline(c)}</th>)}</tr></thead>
          <tbody>{rows.slice(1).map((r, k) => <tr key={k}>{r.map((c, j) => <td key={j}>{inline(c)}</td>)}</tr>)}</tbody>
        </table>,
      );
    } else if (/^(\s*[-*] |\d+\. )/.test(l)) {
      const ordered = /^\d+\. /.test(l);
      const items: string[] = [];
      for (; i < lines.length && /^(\s*[-*] |\d+\. |\s{2,}\S)/.test(lines[i]); i++) {
        if (/^\s{2,}\S/.test(lines[i]) && !/^\s*[-*] /.test(lines[i]) && items.length) items[items.length - 1] += " " + lines[i].trim();
        else items.push(lines[i].replace(/^\s*([-*]|\d+\.) /, ""));
      }
      const lis = items.map((it, j) => <li key={j}>{inline(it)}</li>);
      out.push(ordered ? <ol key={key}>{lis}</ol> : <ul key={key}>{lis}</ul>);
    } else if (l.startsWith(">")) {
      const body: string[] = [];
      for (; i < lines.length && lines[i].startsWith(">"); i++) body.push(lines[i].replace(/^>\s?/, ""));
      out.push(<blockquote key={key}>{inline(body.join(" "))}</blockquote>);
    } else if (l.trim() === "") {
      i++;
    } else {
      const body: string[] = [];
      for (; i < lines.length && lines[i].trim() !== "" && !/^(```|#|\||>|\s*[-*] |\d+\. )/.test(lines[i]); i++) body.push(lines[i]);
      out.push(<p key={key}>{inline(body.join(" "))}</p>);
    }
  }
  return <div className="md">{out}</div>;
}

export function DeveloperSettings({ onError }: { onError: (e: unknown) => void }) {
  const [text, setText] = useState<string | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => { if (open && text === null) api.developerGuide().then(setText).catch(onError); }, [open, text, onError]);
  return (<>
    <p className="hint">{t("dev.hint")}</p>
    <div className="row wrap">
      <button className="btn" aria-expanded={open} onClick={() => setOpen(!open)}><BookOpen size={15} /> {open ? t("dev.hide") : t("dev.read")}</button>
      <button className="btn" onClick={async () => {
        const path = await save({ title: t("dev.saveTitle"), defaultPath: "ChessForge-developer-guide.md", filters: [{ name: "Markdown", extensions: ["md"] }] });
        if (!path) return;
        try { await api.developerGuideSave(path); setSaved(path); } catch (e) { onError(e); }
      }}><Download size={15} /> {t("dev.download")}</button>
    </div>
    {saved && <p className="ok small">{t("dev.saved", { path: saved })}</p>}
    <p className="hint">{t("dev.english")}</p>
    {open && (text ? <div className="guide-reader" tabIndex={0} aria-label={t("dev.title")}><Markdown text={text} /></div> : <p className="dim">{t("common.loading")}</p>)}
  </>);
}

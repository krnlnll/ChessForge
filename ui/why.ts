// Reasons for a move (from the core's explain.rs) as translated sentences.
import type { Commentary, Reason } from "./api";
import { t, tx } from "./i18n";

const pieceOf = (r: Reason) => (r.piece ? tx(`piece.${r.piece}`, r.pieceName ?? r.piece).toLowerCase() : "");

export function reasonText(r: Reason): string {
  return t(`why.${r.key}`, { piece: pieceOf(r), sq: r.sq ?? "", san: r.san ?? "" });
}

/** "Nf3: develops the knight to f3 · expects d5". */
export function reasonsText(rs: Reason[]): string {
  return rs.map(reasonText).join(" · ");
}

/** One commentator line (the local model's wording when it is set up). */
export function commentText(c: Commentary, who: string): string {
  if (c.text) return `${t("comment.tag")} ${c.text}`;
  const head = t("comment.head", { who, san: c.san, verdict: t(`cls.${c.class}`) });
  const better = c.bestSan ? ` ${t("comment.better", { san: c.bestSan, why: reasonsText(c.bestWhy) })}` : "";
  return `${t("comment.tag")} ${head} ${reasonsText(c.why)}.${better}`;
}

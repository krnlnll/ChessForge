// What's new in each version, shown once after an update (and from Settings → About).
// Newest first. Bundled with the app: nothing is downloaded to show it.
import type { Lang } from "./i18n";

export interface Release { version: string; notes: Record<Lang, string[]> }

export const CHANGELOG: Release[] = [
  {
    version: "0.1.0",
    notes: {
      en: [
        "Hex Three: an original three-player chess on a hexagonal board.",
        "Card Chess: every turn you hold a card (double move, freeze, pawn rush, king sprint).",
        "2 v 2 on one board: two players per side take turns.",
        "Special squares in the rule editor: lava, ice and portals.",
        "Split screen: try your own lines on a second board while you play.",
        "Cinematic replay with a 3D camera, and video export (MP4 or WebM).",
        "Backgrounds that follow the time of day, a maximum-contrast theme, and reading the board aloud.",
        "Desktop widget with the exercise of the day.",
        "Automatic backups and folder sync between your computers.",
        "Your double, reasons in words, rivals with memory, nightly tournaments, Forge Net, adaptive difficulty, teach the engine.",
      ],
      es: [
        "Hex Tres: un ajedrez original para tres jugadores en un tablero hexagonal.",
        "Ajedrez con cartas: cada turno tienes una carta (doble jugada, congelar, avance de peones, carrera del rey).",
        "2 contra 2 en un tablero: dos jugadores por bando se turnan.",
        "Casillas especiales en el editor de reglas: lava, hielo y portales.",
        "Pantalla dividida: prueba tus propias líneas en un segundo tablero mientras juegas.",
        "Repetición cinematográfica con cámara 3D y exportación a vídeo (MP4 o WebM).",
        "Fondos que siguen la hora del día, un tema de contraste máximo y lectura del tablero en voz alta.",
        "Widget de escritorio con el ejercicio del día.",
        "Copias de seguridad automáticas y sincronización por carpeta entre tus ordenadores.",
        "Tu doble, razones en palabras, rivales con memoria, torneos nocturnos, Forge Net, dificultad adaptativa, enséñale al motor.",
      ],
    },
  },
];

/** Releases newer than `seen` up to and including `current` (all up to `current` when `seen` is null). */
export function newSince(seen: string | null, current: string, newer: (a: string, b: string) => boolean): Release[] {
  return CHANGELOG.filter((r) => !newer(r.version, current) && (seen === null || newer(r.version, seen)));
}

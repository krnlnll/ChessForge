// What's new in each version, shown once after an update (and from Settings → About).
// Newest first. Bundled with the app: nothing is downloaded to show it.
import type { Lang } from "./i18n";

export interface Release { version: string; notes: Record<Lang, string[]> }

export const CHANGELOG: Release[] = [
  {
    version: "0.3.1",
    notes: {
      en: [
        "Analysis at full power in standard chess now uses ForgeMAX: the best move and its line (no worst move). Capped levels and variants keep the internal engine.",
        "Gauntlet at 10+0.1: ForgeMAX is below the top engines (-308 Elo against Stockfish limited to 3190 in 200 games; -315 against Ethereal, -363 against Komodo 14.1, and far below Berserk, Obsidian and Dragon 2). It is not a rival for full-strength Stockfish.",
        "Syzygy tables made no measurable difference at this time control (0.0 ± 18.2 Elo in 400 games); they stay because they are exact when they apply.",
        "A second net (r3c) scored +24.4 ± 18.2 Elo over the shipped one in 600 games: not proven, so the shipped net stays.",
        "The net trainer now scores every epoch on games kept out of training and keeps the best one.",
      ],
      es: [
        "El análisis a máxima potencia en ajedrez estándar ahora usa ForgeMAX: la mejor jugada y su línea (sin peor jugada). Los niveles limitados y las variantes siguen con el motor interno.",
        "Prueba a 10+0.1: ForgeMAX queda por debajo de los motores top (-308 Elo contra Stockfish limitado a 3190 en 200 partidas; -315 contra Ethereal, -363 contra Komodo 14.1 y muy por debajo de Berserk, Obsidian y Dragon 2). No es rival de Stockfish a plena fuerza.",
        "Las tablas Syzygy no dieron diferencia medible a este ritmo (0,0 ± 18,2 Elo en 400 partidas); se quedan porque son exactas cuando aplican.",
        "Una segunda red (r3c) sacó +24,4 ± 18,2 Elo sobre la incluida en 600 partidas: sin prueba suficiente, se mantiene la actual.",
        "El entrenador de la red ahora puntúa cada época con partidas apartadas del entrenamiento y guarda la mejor.",
      ],
    },
  },
  {
    version: "0.3.0",
    notes: {
      en: [
        "ForgeMAX, a new engine for standard chess on bitboards: it beat the previous engine 40-0, and scored +66.8 ± 61.4 Elo against Stockfish limited to 2700 (100 games at 10+0.1).",
        "Tuned evaluation (Texel, 3 million self-play positions): +365.5 ± 154.7 Elo against the untuned ForgeMAX (46 games at 10+0.1).",
        "A built-in neural net (NNUE) trained on ForgeMAX's own games: +104.8 ± 42.5 Elo against the tuned evaluation (198 games at 10+0.1). It is 1.9x faster than before and picks AVX2 code when the processor has it.",
        "Syzygy endgame tables: choose the folder in Engines (they are not bundled, only the path is stored).",
        "The 3D mind view shows the net's real neurons for ForgeMAX searches, and the camera no longer resets when the data changes.",
        "Engine matches and tuning can run up to 100 games at once, with a warning above 5 (more than 5 spoils strength readings).",
      ],
      es: [
        "ForgeMAX, un motor nuevo para ajedrez estándar sobre bitboards: le ganó 40-0 al motor anterior y logró +66,8 ± 61,4 Elo contra Stockfish limitado a 2700 (100 partidas a 10+0.1).",
        "Evaluación ajustada (Texel, 3 millones de posiciones de autojuego): +365,5 ± 154,7 Elo contra ForgeMAX sin ajustar (46 partidas a 10+0.1).",
        "Una red neuronal integrada (NNUE) entrenada con partidas propias de ForgeMAX: +104,8 ± 42,5 Elo contra la evaluación ajustada (198 partidas a 10+0.1). Es 1,9 veces más rápida que antes y usa AVX2 si el procesador lo tiene.",
        "Tablas de finales Syzygy: elige la carpeta en Motores (no vienen incluidas, solo se guarda la ruta).",
        "La vista 3D de la mente muestra las neuronas reales de la red en las búsquedas de ForgeMAX, y la cámara ya no se reinicia cuando cambian los datos.",
        "Los duelos y el ajuste del motor pueden jugar hasta 100 partidas a la vez, con aviso por encima de 5 (más de 5 falsea las mediciones de fuerza).",
      ],
    },
  },
  {
    version: "0.2.1",
    notes: {
      en: [
        "The board keeps its full size after opening and closing the Engine Lab or other full-screen views (it could shrink to a small square).",
        "Zoom in, zoom out and 100 % in the command palette (Ctrl+K, type \"zoom\").",
      ],
      es: [
        "El tablero mantiene su tamaño completo al abrir y cerrar el Laboratorio u otras vistas a pantalla completa (podía quedarse en un cuadrado pequeño).",
        "Acercar, alejar y zoom 100 % en la paleta de comandos (Ctrl+K, escribe \"zoom\").",
      ],
    },
  },
  {
    version: "0.2.0",
    notes: {
      en: [
        "New style Max (Forge Max): everything to win, all cores but one, the endgame tables and only sound book lines.",
        "A much stronger engine: static exchange, razoring, new extensions and reductions, a smarter table and new evaluation terms (about +220 Elo against the previous version in quick games).",
        "The named opening book grows to 951 lines, each with the engine's evaluation; Max plays only the sound ones.",
        "The Engine Lab: SPRT duels and leagues (with pentanomial counts and nodes per move), tuning, search tree, probes, test batteries, history and reports.",
        "Look and feel: black-and-white looks, 3D surroundings, cinema cameras, photo mode, epic mode, theme editor, piece generator, command palette and shortcuts.",
        "chessforge-engine: the engine as a separate UCI program for other chess apps.",
      ],
      es: [
        "Nuevo estilo Max (Forge Max): todo para ganar, todos los núcleos menos uno, las tablas de finales y solo líneas de libro sanas.",
        "Un motor mucho más fuerte: intercambio estático, razoring, nuevas extensiones y reducciones, una tabla más lista y nuevos términos de evaluación (unos +220 Elo frente a la versión anterior en partidas rápidas).",
        "El libro de aperturas con nombre crece a 951 líneas, cada una con la evaluación del motor; Max juega solo las sanas.",
        "El Laboratorio del motor: duelos SPRT y ligas (con cuenta pentanomial y nodos por jugada), ajuste, árbol de búsqueda, sondas, baterías de prueba, historial e informes.",
        "Aspecto: estilos en blanco y negro, entornos 3D, cámaras de cine, modo foto, modo épico, editor de temas, generador de piezas, paleta de comandos y atajos.",
        "chessforge-engine: el motor como programa UCI aparte para otras apps de ajedrez.",
      ],
    },
  },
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

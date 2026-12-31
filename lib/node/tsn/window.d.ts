declare module "tsn:window" {
  export interface MenuItem { title: string; key?: string; id: number }
  export interface Menu { title: string; items: Array<MenuItem | null> }
  /** Positions are in pixels of the content; mods: 1 shift, 2 control, 4 option, 8 command. */
  export type WindowEvent =
    | { type: "pointer"; kind: "move" | "down" | "up" | "leave"; x: number; y: number; button: number; clicks: number; mods: number }
    | { type: "wheel"; x: number; y: number; dx: number; dy: number; mods: number }
    | { type: "key"; key: string; mods: number; repeat: boolean }
    | { type: "menu"; id: number }
    | { type: "resize"; width: number; height: number; scale: number }
    | { type: "open"; path: string }
  | { type: "drop"; over: boolean }
    | { type: "close" };
  export class Window {
    /** The native layer to hand to tsn:gpu's open(). */
    readonly layer: number;
    width: number;
    height: number;
    scale: number;
    onEvent: ((e: WindowEvent) => void) | null;
    onFrame: ((timeMs: number) => void) | null;
    requestFrame(): void;
    setTitle(title: string): void;
    /** "default", "pointer", "text", "col-resize", "row-resize". */
    setCursor(name: string): void;
    setMenus(menus: Menu[]): void;
    close(): void;
  }
  export function createWindow(init: { width: number; height: number; title?: string; menus?: Menu[] }): Window;
  export function copyText(text: string): void;
  export function pickPath(what?: { folders?: boolean; files?: boolean }): string | null;
}

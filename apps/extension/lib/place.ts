/** Where the button goes: the corner of the player, or just above it. */
export interface Spot { side: "left" | "right"; above: boolean }
const CONTROLS = "button, a, input, select, [role=button], [role=link], [role=slider], [role=menuitem]";
const EDGE = 8;

/** True if the page has a control of its own under these points. */
function taken(box: { x: number; y: number; w: number; h: number }, player: DOMRect, ours: Element): boolean {
  const points = [[0.1, 0.5], [0.5, 0.5], [0.9, 0.5], [0.5, 0.1], [0.5, 0.9]].map(([a, b]) => [box.x + box.w * a!, box.y + box.h * b!]);
  return points.some(([x, y]) => document.elementsFromPoint(x!, y!).some((e) => {
    const control = e === ours ? null : e.closest(CONTROLS);
    if (!control || control === ours) return false;
    // A link around the whole player is not a control at this place.
    const r = control.getBoundingClientRect();
    return r.width * r.height < player.width * player.height / 2;
  }));
}
/** Looks for a free place, so that the player's controls stay usable. */
export function findSpot(player: DOMRect, size: { w: number; h: number }, ours: Element): Spot {
  const x = { right: player.right - size.w - EDGE, left: player.left + EDGE }, top = Math.max(EDGE, player.top + EDGE);
  for (const side of ["right", "left"] as const)
    if (!taken({ x: x[side], y: top, ...size }, player, ours)) return { side, above: false };
  return { side: "right", above: player.top >= size.h + EDGE };
}
/** The top left corner of the button, kept inside the window. */
export function position(player: DOMRect, spot: Spot, size: { w: number; h: number }, menu: { w: number; h: number } | undefined, view: { w: number; h: number }) {
  const w = Math.max(size.w, menu?.w ?? 0), h = size.h + (menu ? menu.h + 6 : 0);
  const left = spot.side === "right" ? player.right - w - EDGE : player.left + EDGE;
  const top = spot.above ? player.top - size.h - 4 : player.top + EDGE;
  const inside = (v: number, room: number) => Math.max(EDGE, Math.min(v, room - EDGE));
  return { left: inside(left, view.w - w), top: inside(top, view.h - h) };
}

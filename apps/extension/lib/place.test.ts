import { expect, test } from "vitest";
import { position } from "./place";

const player = (left: number, top: number, width: number, height: number) => ({ left, top, width, height, right: left + width, bottom: top + height }) as DOMRect;
const view = { w: 1000, h: 600 }, size = { w: 160, h: 32 }, menu = { w: 340, h: 300 };

test("the button sits in the player's corner and stays in the window", () => {
  expect(position(player(100, 50, 640, 360), { side: "right", above: false }, size, undefined, view)).toEqual({ left: 572, top: 58 });
  expect(position(player(100, 50, 640, 360), { side: "left", above: false }, size, undefined, view)).toEqual({ left: 108, top: 58 });
  expect(position(player(100, 50, 640, 360), { side: "right", above: true }, size, undefined, view).top).toBe(14);
  expect(position(player(100, -200, 640, 360), { side: "right", above: false }, size, undefined, view).top).toBe(8);
});
test("the panel of a small player in a corner stays readable", () => {
  expect(position(player(0, 0, 200, 112), { side: "right", above: false }, size, menu, view)).toEqual({ left: 8, top: 8 });
  expect(position(player(840, 480, 160, 90), { side: "right", above: false }, size, menu, view)).toEqual({ left: 652, top: 254 });
});

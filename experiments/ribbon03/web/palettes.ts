// Background followed by three colors assigned to whole trails by their fixed index.
function colors(...hex: number[]) {
  return hex.flatMap((value) => [
    ((value >> 16) & 255) / 255,
    ((value >> 8) & 255) / 255,
    (value & 255) / 255,
  ]);
}

export const COLOR_PRESETS = [
  {
    name: "原色・墨青赭石",
    colors: [0.72, 0.664, 0.616, 0.84, 0.78, 0.67, 0.2, 0.45, 0.5, 0.75, 0.28, 0.12],
  },
  { name: "霜柿丹青", colors: colors(0xe9dec4, 0xa7834c, 0xd94d20, 0x342a22) },
  { name: "青瓷遠山", colors: colors(0xe1e4d2, 0x578a8e, 0x254743, 0xb8a374) },
  { name: "朱砂映雪", colors: colors(0xefede4, 0x89938b, 0xd63824, 0x302b28) },
  { name: "青綠古銅", colors: colors(0x3e5147, 0xc2aa70, 0x4c9c87, 0xd8bc7c) },
  { name: "書卷赭紅", colors: colors(0xdccdb0, 0x90725b, 0x963a2c, 0xe8d6a7) },
  { name: "宮牆杏影", colors: colors(0xe9dece, 0x8a9b7e, 0xc45e43, 0xd4a86d) },
];

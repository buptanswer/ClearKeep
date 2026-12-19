"""Generate crisp Windows app icons (PNG + multi-size ICO) for ClearKeep using pure Python stdlib."""
import math
import os
import struct
import zlib

OUT_DIR = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "src-tauri", "icons")


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return lo if v < lo else (hi if v > hi else v)


def lerp(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def blend(dst: tuple[float, float, float, float], src: tuple[float, float, float, float]) -> tuple[float, float, float, float]:
    sr, sg, sb, sa = src
    dr, dg, db, da = dst
    oa = sa + da * (1.0 - sa)
    if oa <= 1e-6:
        return (0.0, 0.0, 0.0, 0.0)
    return (
        (sr * sa + dr * da * (1.0 - sa)) / oa,
        (sg * sa + dg * da * (1.0 - sa)) / oa,
        (sb * sa + db * da * (1.0 - sa)) / oa,
        oa,
    )


def sdf_round_rect(x: float, y: float, x0: float, y0: float, w: float, h: float, r: float) -> float:
    cx, cy = x0 + w * 0.5, y0 + h * 0.5
    dx = abs(x - cx) - (w * 0.5 - r)
    dy = abs(y - cy) - (h * 0.5 - r)
    return math.hypot(max(dx, 0.0), max(dy, 0.0)) + min(max(dx, dy), 0.0) - r


def sdf_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    pax, pay = px - ax, py - ay
    bax, bay = bx - ax, by - ay
    h = clamp((pax * bax + pay * bay) / (bax * bax + bay * bay + 1e-12))
    return math.hypot(pax - bax * h, pay - bay * h)


def sdf_triangle(px: float, py: float, ax: float, ay: float, bx: float, by: float, cx: float, cy: float) -> float:
    def cross(ux, uy, vx, vy):
        return ux * vy - uy * vx
    d1 = cross(px - ax, py - ay, bx - ax, by - ay)
    d2 = cross(px - bx, py - by, cx - bx, cy - by)
    d3 = cross(px - cx, py - cy, ax - cx, ay - cy)
    inside = (d1 >= 0 and d2 >= 0 and d3 >= 0) or (d1 <= 0 and d2 <= 0 and d3 <= 0)
    edge = min(
        sdf_segment(px, py, ax, ay, bx, by),
        sdf_segment(px, py, bx, by, cx, cy),
        sdf_segment(px, py, cx, cy, ax, ay),
    )
    return -edge if inside else edge


def sample_icon(u: float, v: float, aa: float) -> tuple[float, float, float, float]:
    # Normalized coordinates in 256x256 space
    x, y = u * 256.0, v * 256.0
    col = (0.0, 0.0, 0.0, 0.0)

    def cov(d: float) -> float:
        return clamp(0.5 - d / aa)

    # 1. Background rounded square with Fluent Azure -> Royal Blue -> Emerald gradient
    d_bg = sdf_round_rect(x, y, 14, 14, 228, 228, 54)
    if d_bg < aa:
        t = clamp((x + y - 28.0) / 456.0)
        if t < 0.55:
            k = t / 0.55
            r, g, b = lerp(14/255, 37/255, k), lerp(165/255, 99/255, k), lerp(233/255, 235/255, k)
        else:
            k = (t - 0.55) / 0.45
            r, g, b = lerp(37/255, 5/255, k), lerp(99/255, 150/255, k), lerp(235/255, 105/255, k)
        # Subtle top-left gloss highlight
        gloss = max(0.0, 1.0 - math.hypot(x - 78, y - 54) / 140.0) * 0.14
        col = blend(col, (clamp(r + gloss), clamp(g + gloss), clamp(b + gloss), cov(d_bg)))

    # 2. Back duplicate card (translucent frosted frame)
    d_back = sdf_round_rect(x, y, 48, 52, 126, 108, 18)
    if d_back < aa:
        col = blend(col, (1.0, 1.0, 1.0, 0.28 * cov(d_back)))

    # 3. Soft shadow under front card
    d_sh = sdf_round_rect(x, y + 6, 74, 78, 130, 114, 20)
    if d_sh < 14:
        sh_a = clamp(1.0 - max(0.0, d_sh) / 14.0) * 0.22
        col = blend(col, (10/255, 25/255, 60/255, sh_a))

    # 4. Front sharp photo card
    d_front = sdf_round_rect(x, y, 74, 78, 130, 114, 20)
    if d_front < aa:
        t = clamp((x - 74 + y - 78) / 244.0)
        col = blend(col, (lerp(1.0, 232/255, t), lerp(1.0, 243/255, t), lerp(1.0, 1.0, t), cov(d_front)))

    # 5. Scene inside front card (clipped softly to inner box)
    if d_front < 0.5:
        d_clip = sdf_round_rect(x, y, 86, 90, 106, 90, 12)
        clip_a = cov(d_clip)
        if clip_a > 0:
            # Sun circle
            d_sun = math.hypot(x - 114, y - 118) - 14.5
            if d_sun < aa:
                col = blend(col, (14/255, 165/255, 233/255, cov(d_sun) * clip_a))
            # Left/main mountain
            d_m1 = sdf_triangle(x, y, 84, 178, 127, 128, 170, 178)
            if d_m1 < aa:
                col = blend(col, (37/255, 99/255, 235/255, 0.92 * cov(d_m1) * clip_a))
            # Right peak
            d_m2 = sdf_triangle(x, y, 134, 178, 166, 139, 198, 178)
            if d_m2 < aa:
                col = blend(col, (14/255, 165/255, 233/255, 0.78 * cov(d_m2) * clip_a))

    # 6. Emerald keep checkmark badge
    d_badge_ring = math.hypot(x - 190, y - 184) - 34.0
    if d_badge_ring < aa:
        col = blend(col, (1.0, 1.0, 1.0, cov(d_badge_ring)))
    d_badge = math.hypot(x - 190, y - 184) - 27.5
    if d_badge < aa:
        t = clamp((x - 162 + y - 156) / 110.0)
        col = blend(col, (lerp(16/255, 4/255, t), lerp(185/255, 120/255, t), lerp(129/255, 87/255, t), cov(d_badge)))
    d_chk = min(
        sdf_segment(x, y, 176, 184, 186, 194),
        sdf_segment(x, y, 186, 194, 205, 174),
    ) - 4.2
    if d_chk < aa:
        col = blend(col, (1.0, 1.0, 1.0, cov(d_chk)))

    return col


def render_rgba(size: int) -> bytes:
    buf = bytearray(size * size * 4)
    aa = max(1.0, 256.0 / size) * 1.15
    # 2x2 supersampling for silky smooth edges
    offsets = (0.25, 0.75)
    idx = 0
    for py in range(size):
        for px in range(size):
            ar = ag = ab = aa_sum = 0.0
            for oy in offsets:
                for ox in offsets:
                    r, g, b, a = sample_icon((px + ox) / size, (py + oy) / size, aa)
                    ar += r * a
                    ag += g * a
                    ab += b * a
                    aa_sum += a
            if aa_sum > 1e-6:
                buf[idx] = int(clamp(ar / aa_sum) * 255.0 + 0.5)
                buf[idx + 1] = int(clamp(ag / aa_sum) * 255.0 + 0.5)
                buf[idx + 2] = int(clamp(ab / aa_sum) * 255.0 + 0.5)
                buf[idx + 3] = int(clamp(aa_sum / 4.0) * 255.0 + 0.5)
            idx += 4
    return bytes(buf)


def encode_png(size: int, rgba: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


def write_ico(path: str, entries: list[tuple[int, bytes]]) -> None:
    header = struct.pack("<HHH", 0, 1, len(entries))
    offset = 6 + 16 * len(entries)
    dir_bytes = bytearray()
    payload = bytearray()
    for size, png_data in entries:
        w = 0 if size >= 256 else size
        h = 0 if size >= 256 else size
        dir_bytes.extend(struct.pack("<BBBBHHII", w, h, 0, 0, 1, 32, len(png_data), offset))
        payload.extend(png_data)
        offset += len(png_data)
    with open(path, "wb") as f:
        f.write(header)
        f.write(dir_bytes)
        f.write(payload)


def main() -> None:
    os.makedirs(OUT_DIR, exist_ok=True)
    pngs: dict[int, bytes] = {}
    for s in (16, 32, 48, 64, 128, 256):
        pngs[s] = encode_png(s, render_rgba(s))
    with open(os.path.join(OUT_DIR, "32x32.png"), "wb") as f:
        f.write(pngs[32])
    with open(os.path.join(OUT_DIR, "128x128.png"), "wb") as f:
        f.write(pngs[128])
    with open(os.path.join(OUT_DIR, "128x128@2x.png"), "wb") as f:
        f.write(pngs[256])
    with open(os.path.join(OUT_DIR, "icon.png"), "wb") as f:
        f.write(pngs[256])
    write_ico(os.path.join(OUT_DIR, "icon.ico"), [(s, pngs[s]) for s in (16, 32, 48, 64, 128, 256)])
    print(f"Generated icons in {OUT_DIR}")


if __name__ == "__main__":
    main()

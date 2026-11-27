"""生成 CtrlG 的图标：透明底、只保留字形（Remix Icon 的 send-ins-fill）。

- assets/app.ico        桌面 / exe 图标，淡蓝色字形
- assets/tray-dark.ico  深色任务栏用白色字形
- assets/tray-light.ico 浅色任务栏用近黑色字形

字形来源：Remix Icon 4.9.1 `Business/send-ins-fill`，许可见 assets/RemixIcon-LICENSE.txt。
需要 pip 安装 resvg-py 与 pillow。用法：python tools/make_icon.py
"""

from io import BytesIO
from pathlib import Path

import resvg_py
from PIL import Image

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / 'assets'
SOURCE = ASSETS / 'remix' / 'send-ins-fill.svg'
APP_SIZES = (16, 20, 24, 32, 48, 64, 128, 256)
TRAY_SIZES = (16, 20, 24, 32)
BLUE = '#8AB8FA'
TRAY_DARK = '#FFFFFF'
TRAY_LIGHT = '#1B1B1F'
# 图形在 24 网格里接近铺满，四周留一点空隙，小尺寸才不显拥挤。
INSET = 0.03


def glyph(size: int, color: str) -> Image.Image:
    svg = SOURCE.read_text(encoding='utf-8').replace('currentColor', color)
    inner = max(1, round(size * (1 - 2 * INSET)))
    png = bytes(resvg_py.svg_to_bytes(svg_string=svg, width=inner, height=inner))
    art = Image.open(BytesIO(png)).convert('RGBA')
    canvas = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    offset = (size - inner) // 2
    canvas.alpha_composite(art, (offset, offset))
    return canvas


def save_ico(path: Path, sizes, color: str) -> None:
    frames = [glyph(size, color) for size in sizes]
    frames[-1].save(path, format='ICO', sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    print(f'{path.relative_to(ROOT)} {path.stat().st_size} bytes {len(sizes)} sizes')


def main() -> None:
    save_ico(ASSETS / 'app.ico', APP_SIZES, BLUE)
    save_ico(ASSETS / 'tray-dark.ico', TRAY_SIZES, TRAY_DARK)
    save_ico(ASSETS / 'tray-light.ico', TRAY_SIZES, TRAY_LIGHT)


if __name__ == '__main__':
    main()

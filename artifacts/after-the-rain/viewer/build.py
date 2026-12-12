"""Bundle the viewer, Three.js, and Studio's exported maps into one HTML file."""
import base64
import io
import json
import pathlib
import subprocess

from PIL import Image

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BUILD = ROOT / 'target/offline-viewer'
MODULES = BUILD / 'node_modules'
MAPS = BUILD / 'maps'

def png_uri(image):
    file = io.BytesIO()
    image.save(file, format='PNG', optimize=True)
    return 'data:image/png;base64,' + base64.b64encode(file.getvalue()).decode('ascii')

def rgb(name):
    with Image.open(MAPS / f'rain_{name}.png') as image:
        return image.convert('RGB')

specular = rgb('specular').getchannel('R')
packed = Image.new('RGBA', specular.size, (255, 255, 255, 255))
packed.putalpha(specular)
maps = {name: png_uri(rgb(name)) for name in ('albedo', 'normal', 'orm')}
maps['specular'] = png_uri(packed)
bundle_path = BUILD / 'bundle.js'
entry = BUILD / 'viewer.js'
entry.write_text('const MAPS = ' + json.dumps(maps) + ';' + chr(10) + (HERE / 'viewer.js').read_text(encoding='utf-8-sig'), encoding='utf-8')
subprocess.run(['node', str(MODULES / 'esbuild/bin/esbuild'), str(entry),
                '--bundle', '--minify', '--target=es2020',
                '--outfile=' + str(bundle_path)], check=True)
template = (HERE / 'template.html').read_text(encoding='utf-8-sig')
bundle = bundle_path.read_text(encoding='utf-8').replace('</script', '<\\/script')
bundle = chr(10).join(line.rstrip() for line in bundle.splitlines())
license_text = (MODULES / 'three/LICENSE').read_text(encoding='utf-8')
out = HERE.parent / 'After the Rain.html'
out.write_text(template.replace('/* BUNDLE */', bundle).replace('</head>', f'<!-- Three.js\n{license_text}\n-->\n</head>'), encoding='utf-8')
print(out, out.stat().st_size)

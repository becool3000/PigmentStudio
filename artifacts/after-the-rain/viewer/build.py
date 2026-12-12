"""Refresh the vendored, offline browser runtime used by the Studio exporter."""
import pathlib
import subprocess

HERE = pathlib.Path(__file__).resolve().parent
BUILD = HERE.parents[2] / 'target/offline-viewer'
modules = BUILD / 'node_modules'
entry = BUILD / 'viewer.js'
entry.write_text((HERE / 'viewer.js').read_text(encoding='utf8'), encoding='utf8')
bundle = BUILD / 'bundle.js'
subprocess.run(['node', str(modules / 'esbuild/bin/esbuild'), str(entry), '--bundle',
                '--minify', '--target=es2020', '--outfile=' + str(bundle)], check=True)
license_text = (modules / 'three/LICENSE').read_text(encoding='utf8')
js = bundle.read_text(encoding='utf8').replace('</script', '<\\/script')
js = '\n'.join(line.rstrip() for line in js.splitlines())
(HERE / 'bundle.js').write_text('/*! Three.js\n' + license_text + '*/\n' + js + '\n', encoding='utf8')

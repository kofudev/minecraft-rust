"""Fetch bounded official metadata and optionally clone a public data repository. No JAR download."""
import argparse, hashlib, json, pathlib, subprocess, urllib.request, urllib.parse
ROOT = pathlib.Path(__file__).resolve().parents[1]
MANIFEST = 'https://piston-meta.mojang.com/mc/game/version_manifest_v2.json'
CACHE = ROOT / '.reference-cache'
MAX = 32 * 1024 * 1024
HOSTS = {'piston-meta.mojang.com', 'launchermeta.mojang.com', 'launchermeta.mojang.com', 'piston-data.mojang.com', 'launcher.mojang.com'}
def fetch(url, expected=None, size=None):
    p = urllib.parse.urlparse(url)
    if p.scheme != 'https' or p.hostname not in HOSTS or p.username or p.password:
        raise ValueError('Unexpected metadata URL')
    with urllib.request.urlopen(url, timeout=30) as r:
        dest = urllib.parse.urlparse(r.geturl())
        if dest.scheme != 'https' or dest.hostname not in HOSTS:
            raise ValueError('Unexpected redirect')
        data = r.read(MAX + 1)
    if len(data) > MAX or (size is not None and len(data) != size):
        raise ValueError('Metadata size mismatch')
    if expected and hashlib.sha1(data).hexdigest() != expected:
        raise ValueError('SHA1 mismatch')
    return data
def write(name, data):
    dest = CACHE / name
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_bytes(data)
def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--metadata', action='store_true')
    p.add_argument('--clone-data', action='store_true')
    a = p.parse_args()
    if not (a.metadata or a.clone_data): p.error('Choose --metadata and/or --clone-data')
    CACHE.mkdir(exist_ok=True)
    if a.metadata:
        raw = fetch(MANIFEST)
        manifest = json.loads(raw)
        entry = next(v for v in manifest['versions'] if v['id'] == '1.16.5' and v['type'] == 'release')
        version_raw = fetch(entry['url'], entry.get('sha1'))
        version = json.loads(version_raw)
        if version['id'] != '1.16.5': raise ValueError('Wrong version')
        idx = version['assetIndex']
        index_raw = fetch(idx['url'], idx.get('sha1'), idx.get('size'))
        write('version_manifest_v2.json', raw)
        write('1.16.5.json', version_raw)
        write('asset-index.json', index_raw)
        write('downloads.json', json.dumps({'version': version['id'], 'assetIndex': idx, 'downloads': version['downloads']}, indent=2).encode())
        print('Metadata verified; download URLs and hashes in .reference-cache/downloads.json. No binaries downloaded.')
    if a.clone_data:
        dest = CACHE / 'minecraft-data'
        if not dest.exists():
            subprocess.run(['git','clone','--depth','1','https://github.com/PrismarineJS/minecraft-data.git',str(dest)], check=True)
        rev = subprocess.check_output(['git','-C',str(dest),'rev-parse','HEAD'], text=True).strip()
        origin = subprocess.check_output(['git','-C',str(dest),'remote','get-url','origin'], text=True).strip()
        if origin != 'https://github.com/PrismarineJS/minecraft-data.git': raise ValueError('Unexpected existing repository')
        path = dest / 'data' / 'dataPaths.json'
        mapping = json.loads(path.read_text(encoding='utf-8'))
        selected = mapping.get('pc',{}).get('1.16.5')
        if not selected: raise ValueError('Missing pc/1.16.5 mapping; inspect dataPaths.json')
        write('minecraft-data-selection.json', json.dumps({'commit':rev,'source':origin,'mapping':selected}, indent=2).encode())
        print('Data checkout pinned at', rev, '; inspect licenses before reuse.')
if __name__ == '__main__': main()

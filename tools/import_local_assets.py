"""Import only permitted local Minecraft 1.16.5 assets, with optional cached audio."""
import argparse, hashlib, json, os, pathlib, platform, re, shutil, zipfile
ROOT = pathlib.Path(__file__).resolve().parents[1]
MAX_FILE = 64 * 1024 * 1024
MAX_TOTAL = 512 * 1024 * 1024
PREFIXES = ('assets/minecraft/', 'data/minecraft/')
def safe_relative(name):
    if not isinstance(name,str) or '\\' in name or ':' in name or '\x00' in name or name.startswith('/'):
        raise ValueError('Unsafe path')
    parts = name.split('/')
    if any(p in ('','.', '..') for p in parts): raise ValueError('Unsafe path')
    return pathlib.Path(*parts)
def safe_target(base, name):
    path = base / safe_relative(name)
    if not path.resolve().is_relative_to(base.resolve()): raise ValueError('Path escape')
    return path
def default_dir():
    if platform.system() == 'Windows': return pathlib.Path(os.environ.get('APPDATA', str(pathlib.Path.home()))) / '.minecraft'
    if platform.system() == 'Darwin': return pathlib.Path.home() / 'Library/Application Support/minecraft'
    return pathlib.Path.home() / '.minecraft'
def extract(jar, out):
    count = total = 0
    seen = set()
    with zipfile.ZipFile(jar) as z:
        for item in z.infolist():
            if item.is_dir() or not item.filename.startswith(PREFIXES): continue
            target = safe_target(out, item.filename)
            if target in seen: raise ValueError('Duplicate entry')
            seen.add(target)
            if item.file_size > MAX_FILE or total + item.file_size > MAX_TOTAL: raise ValueError('Archive size limit')
            target.parent.mkdir(parents=True, exist_ok=True)
            with z.open(item) as src, target.open('wb') as dst:
                shutil.copyfileobj(src, dst, 1024 * 1024)
            count += 1; total += item.file_size
    if not count: raise ValueError('No matching assets')
    return count, total
def copy_audio(mc, index, out):
    obj = json.loads(index.read_text(encoding='utf-8'))['objects']
    copied = missing = total = 0
    for name, info in obj.items():
        if not name.startswith('minecraft/sounds/'): continue
        h = info['hash']; size = info['size']
        if not re.fullmatch('[0-9a-f]{40}',h) or not isinstance(size,int) or size < 0 or size > MAX_FILE:
            raise ValueError('Invalid object metadata')
        src = mc / 'assets' / 'objects' / h[:2] / h
        if not src.resolve().is_relative_to((mc/'assets'/'objects').resolve()): raise ValueError('Object path escape')
        if not src.is_file(): missing += 1; continue
        if src.stat().st_size != size: raise ValueError('Invalid object size')
        if total + size > 1024*1024*1024: raise ValueError('Audio total limit')
        data = src.read_bytes()
        if hashlib.sha1(data).hexdigest() != h: raise ValueError('Invalid object hash')
        dest = safe_target(out, 'assets/' + name)
        dest.parent.mkdir(parents=True,exist_ok=True); dest.write_bytes(data)
        copied += 1; total += size
    return {'copied':copied,'missing':missing,'bytes':total}
def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--minecraft-dir',type=pathlib.Path,default=default_dir())
    p.add_argument('--confirm-rights',action='store_true')
    p.add_argument('--audio',action='store_true')
    a=p.parse_args()
    if not a.confirm_rights: p.error('Confirm you have rights for the intended local use, or use original fallback assets.')
    mc=a.minecraft_dir.resolve(); version=mc/'versions'/'1.16.5'; jar=version/'1.16.5.jar'; vjson=version/'1.16.5.json'
    meta=json.loads(vjson.read_text(encoding='utf-8'))
    if meta['id']!='1.16.5': raise ValueError('Wrong version')
    client=meta.get('downloads',{}).get('client',{})
    if not client.get('sha1') or client.get('size') is None: raise ValueError('Missing client hash/size; use official version metadata')
    if jar.stat().st_size != client['size'] or jar.stat().st_size > MAX_TOTAL: raise ValueError('Unexpected jar size')
    if hashlib.sha1(jar.read_bytes()).hexdigest()!=client['sha1']: raise ValueError('Client hash mismatch')
    out=ROOT/'.local-assets'/'1.16.5'
    out.mkdir(parents=True,exist_ok=False)
    count,total=extract(jar,out); report={'version':'1.16.5','files':count,'bytes':total,'client_sha1':client['sha1']}
    if a.audio:
        idx=meta['assetIndex']; iid=idx['id']
        if not re.fullmatch('[A-Za-z0-9._-]+',iid) or iid in ('.','..'): raise ValueError('Invalid index ID')
        index=mc/'assets'/'indexes'/(iid+'.json')
        raw=index.read_bytes()
        if len(raw)>32*1024*1024 or len(raw)!=idx['size'] or hashlib.sha1(raw).hexdigest()!=idx['sha1']: raise ValueError('Index hash/size mismatch')
        report['audio']=copy_audio(mc,index,out)
    (out/'IMPORT_REPORT.json').write_text(json.dumps(report,indent=2),encoding='utf-8')
    print(json.dumps(report,indent=2)); print('Local assets only; do not commit or distribute.')
if __name__=='__main__': main()

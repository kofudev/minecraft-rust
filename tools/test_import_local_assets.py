import pathlib, tempfile, unittest, zipfile, hashlib, json
from import_local_assets import safe_relative, extract, copy_audio
class ImportTests(unittest.TestCase):
    def test_path(self):
        self.assertEqual(safe_relative('assets/minecraft/a.png'),pathlib.Path('assets/minecraft/a.png'))
        for p in ('../bad','assets/../bad','/abs','C:/abs','a\\b','a//b'):
            with self.subTest(p=p), self.assertRaises(ValueError): safe_relative(p)
    def test_only_assets(self):
        with tempfile.TemporaryDirectory() as d:
            p=pathlib.Path(d); z=p/'fake.jar'; out=p/'out'
            with zipfile.ZipFile(z,'w') as f:
                f.writestr('assets/minecraft/textures/fake.png',b'abc')
                f.writestr('data/minecraft/recipes/test.json',b'{}')
                f.writestr('Main.class',b'ignore')
            self.assertEqual(extract(z,out),(2,5)); self.assertFalse((out/'Main.class').exists())
    def test_traversal(self):
        with tempfile.TemporaryDirectory() as d:
            p=pathlib.Path(d); z=p/'fake.jar'
            with zipfile.ZipFile(z,'w') as f: f.writestr('assets/minecraft/../../escape',b'x')
            with self.assertRaises(ValueError): extract(z,p/'out')
    def test_audio_hash(self):
        with tempfile.TemporaryDirectory() as d:
            p=pathlib.Path(d); data=b'fake audio'; h=hashlib.sha1(data).hexdigest(); src=p/'assets'/'objects'/h[:2]/h
            src.parent.mkdir(parents=True); src.write_bytes(data); idx=p/'index.json'; idx.write_text(json.dumps({'objects':{'minecraft/sounds/test.ogg':{'hash':h,'size':len(data)}}}))
            self.assertEqual(copy_audio(p,idx,p/'out')['copied'],1)
            src.write_bytes(b'wrong')
            with self.assertRaises(ValueError): copy_audio(p,idx,p/'out2')
if __name__=='__main__': unittest.main()

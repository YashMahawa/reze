#!/usr/bin/env python3
"""Install the verified Linux CLI/AppImage from the current public release, or on
macOS link the `reze` CLI bundled in Reze.app onto your PATH."""
import argparse,base64,hashlib,json,os,platform,re,shutil,subprocess,sys,tempfile,time,urllib.request
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--prefix',type=Path,default=Path.home()/'.local');p.add_argument('--dry-run',action='store_true')
p.add_argument('--app',type=Path,help='macOS: the Reze.app to link (default: /Applications or ~/Applications)')
# Reze.app carries the `reze` agent CLI (`reze mcp` is its MCP server) at this
# bundle-relative path; packaging/macos/make-dmg.sh puts it there.
MAC_CLI=Path('Contents/Resources/bin/reze')
def install_mac():
    apps=[a.app.expanduser()] if a.app else [Path('/Applications/Reze.app'),Path.home()/'Applications/Reze.app']
    app=next((x for x in apps if (x/MAC_CLI).is_file()),None)
    if app is None:raise SystemExit('Reze.app with its bundled CLI was not found in '+' or '.join(map(str,apps))+'. Install the latest Reze DMG (drag Reze to Applications), then run this again.')
    source=(app/MAC_CLI).resolve();target=a.prefix.expanduser()/'bin'/'reze'
    if a.dry_run:print(json.dumps({'app':str(app),'cli':str(source),'destination':str(target)}));raise SystemExit(0)
    target.parent.mkdir(parents=True,exist_ok=True)
    backup=None
    if target.is_symlink() and target.resolve()==source:pass
    else:
        if target.exists() or target.is_symlink():
            backup=target.with_name('reze.previous-'+str(time.time_ns()));target.rename(backup)
        try:target.symlink_to(source)
        except Exception:
            if backup:backup.rename(target)
            raise
    on_path=str(target.parent) in os.environ.get('PATH','').split(os.pathsep)
    print(json.dumps({'installed':str(target),'cli':str(source),'mcp':str(target)+' mcp','backup':str(backup) if backup else None,
                      'note':None if on_path else 'Add '+str(target.parent)+' to PATH, e.g. echo \'export PATH="'+str(target.parent)+':$PATH"\' >> ~/.zprofile'}))
    raise SystemExit(0)
# Ed25519 release key (DER, base64), as packaging/linux/install.sh: it signs
# SHA256SUMS-linux, which lists the AppImage's SHA-256.
RELEASE_KEY='MCowBQYDK2VwAyEAn4frX4LdcGGQSjIpP+IJx2Xg0laH3xsrY9a502/dlTw='
APPIMAGE=re.compile(r'(?:Reze|Super-MD)-[0-9][0-9A-Za-z.+~-]*-x86_64\.AppImage')
def fetch(url):
    return urllib.request.urlopen(urllib.request.Request(url,headers={'User-Agent':'Reze-CLI-installer'}),timeout=60)
def pick_appimage(sums_text):
    """The AppImage named in SHA256SUMS-linux, and its SHA-256."""
    for line in sums_text.splitlines():
        digest,_,name=line.partition('  ')
        if re.fullmatch(r'[0-9a-f]{64}',digest) and APPIMAGE.fullmatch(name.strip()):return name.strip(),digest
    raise SystemExit('The release lists no Linux AppImage')
def verify_sums(sums,signature,key=RELEASE_KEY):
    """Check SHA256SUMS-linux against Reze's release key with OpenSSL 3; as
    install.sh, without OpenSSL 3 only the HTTPS checksum is checked."""
    openssl=shutil.which('openssl')
    usage=subprocess.run([openssl,'pkeyutl','-help'],capture_output=True,text=True) if openssl else None
    if usage is None or '-rawin' not in usage.stdout+usage.stderr:
        print('OpenSSL 3 is not available: checked the SHA-256 over HTTPS but not the release signature.',file=sys.stderr);return False
    with tempfile.TemporaryDirectory() as folder:
        folder=Path(folder);(folder/'key.der').write_bytes(base64.b64decode(key));(folder/'sums').write_bytes(sums);(folder/'sig').write_bytes(signature)
        result=subprocess.run([openssl,'pkeyutl','-verify','-pubin','-keyform','DER','-inkey',str(folder/'key.der'),'-rawin','-in',str(folder/'sums'),'-sigfile',str(folder/'sig')],capture_output=True)
    if result.returncode!=0:raise SystemExit("The release signature does not match Reze's key; nothing was installed")
    return True
def install_linux():
    # The newest release, pre-releases included (GitHub's "latest" skips them).
    with fetch('https://api.github.com/repos/YashMahawa/reze/releases?per_page=20') as response:release=json.load(response)[0]
    assets={x['name']:x for x in release['assets']}
    if 'SHA256SUMS-linux' not in assets or 'SHA256SUMS-linux.sig' not in assets:raise SystemExit('The release has no signed Linux checksums')
    with fetch(assets['SHA256SUMS-linux']['browser_download_url']) as response:sums=response.read(65536)
    with fetch(assets['SHA256SUMS-linux.sig']['browser_download_url']) as response:signature=response.read(4096)
    verify_sums(sums,signature)
    name,expected=pick_appimage(sums.decode())
    asset=assets.get(name)
    if asset is None:raise SystemExit('The release lists '+name+' but does not carry it')
    if asset.get('digest') and asset['digest']!='sha256:'+expected:raise SystemExit('Release checksum metadata does not agree')
    target=a.prefix.expanduser()/'bin'/'super-md'
    if a.dry_run:print(json.dumps({'release':release['tag_name'],'asset':name,'sha256':expected,'destination':str(target)}));raise SystemExit(0)
    target.parent.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.super-md-install-',dir=target.parent) as directory:
        staged=Path(directory)/'super-md';digest=hashlib.sha256();count=0
        with fetch(asset['browser_download_url']) as response,staged.open('wb') as output:
            while block:=response.read(1024*1024):
                count+=len(block)
                if count>asset['size'] or count>700_000_000:raise SystemExit('Installer download exceeds its declared size')
                digest.update(block);output.write(block)
        if count!=asset['size'] or digest.hexdigest()!=expected:raise SystemExit('Installer checksum verification failed')
        staged.chmod(0o755)
        backup=None
        if target.exists() or target.is_symlink():
            backup=target.with_name('super-md.previous-'+str(time.time_ns()));target.rename(backup)
        try:os.replace(staged,target)
        except Exception:
            if backup:backup.rename(target)
            raise
    print(json.dumps({'installed':str(target),'version':release['tag_name'],'backup':str(backup) if backup else None}))
if __name__=='__main__':
    a=p.parse_args()
    if platform.system()=='Darwin':install_mac()
    if platform.system()!='Linux' or platform.machine() not in ('x86_64','amd64'):
        raise SystemExit('Use the Windows desktop installer; its CLI and MCP server are included. See README.md.')
    install_linux()

"""Isolated 7.8.7 smoke test using only a self-written game. No network."""
import argparse
import json
from pathlib import Path
import runpy
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
ENV = runpy.run_path(str(ROOT / 'scripts/test-renpy.py'))['environment']
SCRIPT = '''define config.name = _("Station")
define config.version = "1.0"
label start:
    "Last train."
    return
'''
PROBE = '''init 999 python:
    import os
    if os.environ.get("DROP_TEST_PROBE"):
        with open(os.environ["DROP_TEST_PROBE"], "wb") as f:
            f.write(renpy.translate_string("Last train.").encode("utf-8"))
'''


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--cli', type=Path, default=ROOT / 'target/release/droplingo.exe')
    parser.add_argument('--sdk', type=Path, default=ROOT / '.tools/renpy-7.8.7-sdk')
    args = parser.parse_args()
    sdk = args.sdk.resolve()
    cli = args.cli.resolve()
    base = Path(tempfile.mkdtemp(prefix='sdk7-', dir=ROOT / 'target'))
    print(base, flush=True)
    project = base / 'Station'
    game = project / 'game'
    game.mkdir(parents=True)
    script = game / 'script.rpy'
    script.write_text(SCRIPT, encoding='utf8')
    probe = game / 'probe.rpy'
    dictionary = base / 'zh.json'
    dictionary.write_text(json.dumps({'Station': '车站', 'Last train.': '末班车。'}), encoding='utf8')
    env = ENV(base / 'profile')

    def run(*args, **extra):
        result = subprocess.run(args, cwd=project, timeout=60, capture_output=True,
                                creationflags=subprocess.CREATE_NO_WINDOW, env=dict(env, **extra))
        if result.returncode:
            raise RuntimeError((result.stdout + result.stderr).decode('utf8', 'replace')[-1800:])
        return result.stdout

    def compile_game(**extra):
        run(sdk / 'lib/py2-windows-x86_64/python.exe', sdk / 'renpy.py', project, 'compile',
            '--savedir', base / 'saves', **extra)

    compile_game()
    assert (game / 'script.rpyc').is_file()
    script.rename(base / 'original.rpy')
    data = json.loads(run(cli, 'scan', project))
    assert data['compiled'] == 1 and data['count'] >= 1, data
    run(cli, 'translate', project, '--dictionary', dictionary)
    probe.write_text(PROBE, encoding='utf8')
    translated = base / 'observed.txt'
    compile_game(DROP_TEST_PROBE=str(translated))
    assert translated.read_text('utf8') == '末班车。'
    assert (game / 'zz_droplingo.rpyc').is_file()
    run(cli, 'uninstall', project)
    assert not list(game.glob('zz_droplingo.*'))
    restored = base / 'restored.txt'
    compile_game(DROP_TEST_PROBE=str(restored))
    assert restored.read_text('utf8') == 'Last train.'
    print('PASS RenPy 7.8.7 compiled-only scan, translation, original string after uninstall')


if __name__ == '__main__':
    main()

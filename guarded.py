from pathlib import Path
import runpy, os, sys
assert os.environ.get('GITHUB_ACTIONS')=='true' and os.environ.get('RUNNER_ENVIRONMENT')=='github-hosted' and sys.platform=='darwin'
sys.path.insert(0,str(Path('tools/ci/data-mac').resolve()))
import mac_guard
sys.argv=sys.argv[1:]
with mac_guard.ours():
    runpy.run_path(sys.argv[0],run_name='__main__')

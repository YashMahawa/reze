// Runs Reze's shared cell runner in Pyodide. All files come from the app: Python
// itself, and the packages the reader installed.
import { loadPyodide } from './pyodide.mjs'

const here = new URL('./', import.meta.url).href
let python = null

/** `all` offers every package Pyodide has, from its site: only to find what a package needs. */
async function start(all) {
  const made = await loadPyodide({
    indexURL: here,
    lockFileURL: here + (all ? 'pyodide-lock.json' : 'lock.json'),
    packageBaseUrl: all ? all : here,
    stdout: () => {}, stderr: () => {},
  })
  const runner = await (await fetch(here + 'reze_runner.py')).text()
  made.FS.writeFile('/home/pyodide/reze_runner.py', runner)
  // The runner's own package folder is Android's; Pyodide has its packages on the path already.
  made.runPython(`
import sys, types
_named = types.ModuleType("reze_packages")
_named.provider = lambda name: name
sys.modules["reze_packages"] = _named
import reze_runner
reze_runner._use_packages = lambda site: None
`)
  return made
}

async function answer({ id, op, code, plot, spec, base }) {
  try {
    if (op === 'find') {
      const full = await start(base)
      await full.loadPackage('micropip')
      full.globals.set('_spec', spec)
      const found = await full.runPythonAsync(`
import importlib.metadata, json, micropip
await micropip.install(_spec)
# The modules each package gives: many name them nowhere else.
_gives = {}
for _module, _from in importlib.metadata.packages_distributions().items():
    for _name in _from:
        _gives.setdefault(_name, []).append(_module)
json.dumps({"names": [p.name for p in micropip.list().values() if p.name != "micropip"], "gives": _gives, "lock": json.loads(micropip.freeze())})
`)
      return postMessage({ id, result: found })
    }
    python ??= await start(null)
    await python.loadPackagesFromImports(code, { messageCallback() {}, errorCallback() {} })
    // Matplotlib's own colours, each a step off, so that the app can put the theme's in their place.
    python.FS.mkdirTree('/tmp/matplotlib')
    python.FS.writeFile('/tmp/matplotlib/matplotlibrc', plot)
    python.globals.set('_code', code)
    postMessage({ id, result: python.runPython('reze_runner.run(_code, "/tmp/matplotlib", "")') })
  } catch (error) {
    postMessage({ id, error: String(error?.message ?? error) })
  }
}

let last = Promise.resolve()
onmessage = event => { last = last.then(() => answer(event.data)) }

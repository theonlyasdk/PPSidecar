// PPSidecar Premiere Pro ExtendScript Host (ES3-safe — no JSON.parse required)
// Finds or creates the target bin and imports downloaded files directly into it.

function ppsFindOrCreateBin(binName) {
  if (!app.project || !app.project.rootItem) return null;
  var root = app.project.rootItem;
  for (var i = 0; i < root.children.numItems; i++) {
    var child = root.children[i];
    if (child && child.type === ProjectItemType.BIN && child.name === binName) {
      return child;
    }
  }
  return root.createBin(binName);
}

function ppsImportFiles(binName, paths) {
  try {
    if (!app.project) return "NO_PROJECT";
    var targetBin = binName && String(binName).length ? String(binName) : "PPSidecar";
    if (!paths || !paths.length) return "EMPTY";
    var bin = ppsFindOrCreateBin(targetBin);
    var ok = app.project.importFiles(paths, true, bin || app.project.rootItem, false);
    return ok ? "OK" : "IMPORT_FAILED";
  } catch (e) {
    return "ERR:" + String(e);
  }
}

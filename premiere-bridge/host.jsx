// PPSidecar Premiere Pro ExtendScript Host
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

function ppsImportFiles(payloadJson) {
  try {
    if (!app.project) return "NO_PROJECT";
    var data = JSON.parse(payloadJson);
    var binName = data.binName || "PPSidecar";
    var paths = data.paths || [];
    if (!paths.length) return "EMPTY";
    var bin = ppsFindOrCreateBin(binName);
    var ok = app.project.importFiles(paths, true, bin || app.project.rootItem, false);
    return ok ? "OK" : "IMPORT_FAILED";
  } catch (e) {
    return "ERR:" + String(e);
  }
}

#!/usr/bin/env python3
"""Restaure une sauvegarde sans Ruche :  python3 restaurer.py snapshots/ID/DATE.jsonl.gz DOSSIER_VIDE"""
import gzip, json, os, sys

here = os.path.dirname(os.path.abspath(__file__))
if len(sys.argv) != 3:
    sys.exit(__doc__)
with gzip.open(sys.argv[1], "rt", encoding="utf-8") as lines:
    roots = json.loads(next(lines))["roots"]
    for line in lines:
        f = json.loads(line)
        name = str(f["root"]) + "-" + os.path.basename(roots[f["root"]])
        out = os.path.join(sys.argv[2], name, f["path"])
        os.makedirs(os.path.dirname(out), exist_ok=True)
        if f.get("link") is not None:
            os.symlink(f["link"], out)
            continue
        with open(out, "xb") as w:
            for c in f["chunks"]:
                with gzip.open(os.path.join(here, "chunks", c[:2], c + ".gz")) as r:
                    w.write(r.read())
        os.utime(out, ns=(f["mtime"], f["mtime"]))

# Reúne las licencias de las bibliotecas: python instalador/licencias.py <archivo>
import json,subprocess,glob,os,sys
m=json.loads(subprocess.run(["cargo","metadata","--format-version","1","--filter-platform","x86_64-pc-windows-msvc"],capture_output=True, check=True).stdout)
pk={p["id"]:p for p in m["packages"]}; nodos={n["id"]:n for n in m["resolve"]["nodes"]}
cola=[i for i,p in pk.items() if p["name"] in("calco","calco-ia")]; vistos=set()
while cola:
    i=cola.pop()
    if i in vistos: continue
    vistos.add(i)
    for d in nodos[i]["deps"]:
        if any(k["kind"] is None for k in d["dep_kinds"]) and not any("proc-macro" in t["kind"] for t in pk[d["pkg"]]["targets"]): cola.append(d["pkg"])
textos={}; sin=[]
for i in sorted(vistos,key=lambda i:pk[i]["name"]):
    p=pk[i]
    if p["name"].startswith("calco"): continue
    dir=os.path.dirname(p["manifest_path"]); n=f'{p["name"]} {p["version"]} ({p["license"]})'
    fs=[f for f in glob.glob(dir+"/*")+glob.glob(dir+"/LICENSES/*") if os.path.isfile(f) and os.path.basename(f).upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE","LICENSEREF-SLINT-ROYALTY"))]
    if not fs: sin.append(n)
    for f in fs: textos.setdefault(open(f,encoding="utf8",errors="replace").read().strip(),[]).append(n)
with open(sys.argv[1],"w",encoding="utf8") as o:
    o.write("El código de Calco tiene licencia MIT (ver LICENCIA.txt). calco-ia.exe incluye TinyASR y se distribuye con GPL-3.0 (ver LICENCIA-GPL-3.0.txt).\nCódigo completo: https://github.com/K31NER/calco\n\nEstas son las bibliotecas que incluye, cada una con su licencia.\n\n")
    if sin: o.write("Sin texto propio en su paquete; vale la licencia indicada:\n"+"\n".join("  "+s for s in sin)+"\n\n")
    o.write("Iconos: Lucide (ISC, https://lucide.dev/license) y Simple Icons (CC0-1.0).\n")
    for t,ns in textos.items(): o.write("\n"+"="*78+"\n"+"\n".join(dict.fromkeys(ns))+"\n"+"-"*78+"\n"+t+"\n")
print(len(vistos)-3,"bibliotecas,",len(textos),"textos, sin texto:",sin)

#!/bin/sh
# Jalankan dari akar repositori setelah docker build -t nax-site:hris-local osc_site.
set -eu
umask 077
secret=$(mktemp osc_docs/secrets/ms02-ui.XXXXXX)
trap 'test -z "${id:-}" || docker stop "$id" >/dev/null; unlink "$secret"' EXIT
openssl rand -hex 32 >"$secret"
id=$(docker run --rm -d -p 127.0.0.1::3000 -e OSC_REST_BASE_URL=http://127.0.0.1:8080  -e BFF_SESSION_SECRET_FILE=/tmp/key "${SITE_IMAGE:-nax-site:hris-local}")
docker exec -i "$id" sh -c 'umask 077; cat > /tmp/key' <"$secret"
docker exec -i "$id" sh -c 'cat > /tmp/mock.cjs' <<'JS'
const id = "11111111-1111-4111-8111-111111111111";
const token = "test." + Buffer.from(JSON.stringify({exp:Date.now()/1000+600})).toString("base64url") + ".test";
require("http").createServer((req, res) => {
  res.setHeader("Content-Type", "application/json");
  if (req.url === "/healthz") return res.end("{}");
  if (req.url.endsWith("/platform/login")) return res.end(JSON.stringify({access_token:token}));
  if (req.url === "/api/v1/platform/companies" && req.method === "GET")
    return res.end(JSON.stringify([{company_id:id,code:"QA",name:"QA",hris_url:null,is_active:true}]));
  if (req.url.startsWith("/api/v1/platform/companies") && ["POST","PATCH"].includes(req.method)) {
    let body = "";
    req.on("data", chunk => body += chunk);
    req.on("end", () => {
      const {hris_url} = JSON.parse(body);
      res.writeHead(hris_url === "http://hris.local:8080/Login.asmx/CheckLogin" ? 200 : 400).end("{}");
    });
    return;
  }
  if (req.url.endsWith("/auth/login")) return res.end(JSON.stringify({status:"authenticated",access_token:token,refresh_token:token}));
  if (req.url.endsWith("/protected/workspace")) return res.end(JSON.stringify({companies:[{id,code:"QA",name:"Test"}],sections:["SM01","SM04","MS02","MS03","AM05","SM00","NM01","SC01"]}));
  if (req.url.endsWith("/status-page/"+id)) return res.end(JSON.stringify({name:"Kasir",status:"UP",target_url:"private"}));
  res.writeHead(404).end("{}");
}).listen(8080, "127.0.0.1");
JS
docker exec -d "$id" node /tmp/mock.cjs
export MS02_TEST_PORT=$(docker port "$id" 3000/tcp | cut -d: -f2)
curl --retry 8 --retry-delay 1 --retry-all-errors -fsS "http://127.0.0.1:$MS02_TEST_PORT/api/health" >/dev/null
PYTHONDONTWRITEBYTECODE=1 uv run --offline --no-project --python 3.11 --with playwright python osc_docs/test_flows/ms02_ui.py

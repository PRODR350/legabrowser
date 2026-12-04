#!/bin/sh
# Construit et démarre LegaBrowser, en reprenant les réglages et les données d'un conteneur « LegaSplice ».
set -eu
cd "$(dirname "$0")"

old=""
for name in legabrowser legasplice; do
  if docker container inspect "$name" >/dev/null 2>&1; then old=$name; break; fi
done
if [ -z "$old" ]; then
  for filter in label=com.docker.compose.service=legasplice ancestor=legasplice; do
    old=$(docker ps -aq --filter "$filter" | head -n 1)
    [ -z "$old" ] || break
  done
fi

touch .env
if [ -s .env ] && [ -n "$(tail -c 1 .env)" ]; then echo >> .env; fi
# N'écrase jamais un réglage déjà présent dans .env.
keep() {
  if [ -n "$2" ] && ! grep -q "^$1=" .env; then echo "$1=$2" >> .env; fi
}
read_old() { docker container inspect -f "$1" "$old"; }

keep LIBRARY_PATH "${LIBRARY_PATH:-}"
keep LS_HOST "${LS_HOST:-}"
keep LS_PORT "${LS_PORT:-}"

if [ -n "$old" ]; then
  volume=$(read_old '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}')
  if [ -z "$volume" ]; then
    echo "Les données du conteneur $old ne sont pas dans un volume Docker : arrêt, rien n'a été modifié." >&2
    exit 1
  fi
  keep LS_VOLUME "$volume"
  keep LIBRARY_PATH "$(read_old '{{range .Mounts}}{{if eq .Destination "/library"}}{{.Source}}{{end}}{{end}}')"
  keep LS_PORT "$(read_old '{{with index .HostConfig.PortBindings "8787/tcp"}}{{(index . 0).HostPort}}{{end}}')"
  ip=$(read_old '{{with index .HostConfig.PortBindings "8787/tcp"}}{{(index . 0).HostIp}}{{end}}')
  keep LS_HOST "${ip:-0.0.0.0}"
  for key in LS_ALLOW_REGISTRATION LS_MAX_UPLOAD_MB LS_SECURE_COOKIE; do
    keep "$key" "$(read_old '{{range .Config.Env}}{{println .}}{{end}}' | sed -n "s/^$key=//p")"
  done
else
  volumes=$(docker volume ls -q | grep -E '(^|_)legasplice-data$' || true)
  if [ "$(printf '%s\n' "$volumes" | grep -c .)" -gt 1 ] && ! grep -q '^LS_VOLUME=' .env; then
    echo "Plusieurs anciens volumes trouvés ; indique le bon avec LS_VOLUME=... dans .env :" >&2
    echo "$volumes" >&2
    exit 1
  fi
  keep LS_VOLUME "$volumes"
  keep LS_HOST 0.0.0.0
fi

if ! grep -q '^LIBRARY_PATH=' .env; then
  echo "Dossier de samples inconnu. Relance avec : LIBRARY_PATH=/chemin/des/samples sh maj-docker.sh" >&2
  exit 1
fi

echo "Réglages utilisés :"
cat .env

# L'ancien conteneur tourne pendant la construction et n'est retiré qu'une fois l'image prête ; son volume reste.
docker compose build
if [ -n "$old" ]; then docker rm -f "$old" >/dev/null; fi
docker compose up -d
docker compose ps

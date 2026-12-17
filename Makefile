# Atajos del proyecto. `make` o `make ayuda` los lista.
SHELL := /bin/bash
.DEFAULT_GOAL := ayuda
-include .env
export

COMPOSE := docker compose

.PHONY: ayuda dev abajo logs migrar backend-formato backend-lint backend-pruebas openapi \
        frontend-instalar frontend-check frontend-build e2e-instalar e2e esquema-pruebas verificar-rls comparar-diseno \
        respaldo respaldo-pruebas carga modulo ci

ayuda: ## Muestra esta ayuda
	@grep -hE '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) | awk 'BEGIN{FS=":.*## "}{printf "  \033[1m%-18s\033[0m %s\n", $$1, $$2}'

dev: ## Levanta todo en modo desarrollo: http://localhost:8000
	@./infra/crear-env.sh
	@# Los servicios del backend comparten la imagen: se construye una vez (construidas a la vez, sin buildx,
	@# compilan varias veces y chocan al etiquetarla) y `up` la usa. La de los respaldos es otra.
	$(COMPOSE) build migraciones respaldo
	$(COMPOSE) up -d --wait --remove-orphans
	@echo "Listo: http://localhost:8000  ·  salud de la API: http://localhost:8000/api/salud/lista"

abajo: ## Detiene los contenedores (conserva los datos)
	$(COMPOSE) down

logs: ## Sigue los logs de la API y el worker
	$(COMPOSE) logs -f api worker

migrar: ## Aplica las migraciones pendientes
	$(COMPOSE) run --rm migraciones

backend-formato: ## Formatea el código del backend
	cd backend && cargo fmt --all

backend-lint: ## Formato y clippy sin advertencias
	cd backend && cargo fmt --all -- --check
	cd backend && cargo clippy --workspace --all-targets --all-features -- -D warnings

backend-pruebas: ## Pruebas unitarias y de integración (usa la base de `make dev`)
	cd backend && cargo test --workspace --all-features

openapi: ## Regenera la especificación OpenAPI y los tipos del frontend
	cd backend && cargo run -q --bin notiasis -- openapi > ../frontend/src/compartido/api/openapi.json
	cd frontend && pnpm generar:api

frontend-instalar: ## Instala las dependencias del frontend
	cd frontend && pnpm install --frozen-lockfile

frontend-check: ## Revisa los tipos del frontend
	cd frontend && pnpm check

frontend-build: ## Compila el frontend
	cd frontend && pnpm build

e2e-instalar: ## Instala Playwright y Chromium
	cd e2e && pnpm install --frozen-lockfile && pnpm exec playwright install chromium

e2e: ## Pruebas de punta a punta contra `make dev`
	cd e2e && pnpm test

esquema-pruebas: ## Aplica el diseño de la base (docs/diseno) y corre sus 30 pruebas
	./backend/scripts/probar-diseno.sh

verificar-rls: ## Toda tabla con empresa_id tiene seguridad por filas (migraciones reales)
	./backend/scripts/verificar-rls.sh

comparar-diseno: ## Las tablas de las migraciones coinciden con el diseño (docs/diseno/esquema.sql)
	./backend/scripts/comparar-con-diseno.sh

respaldo: ## Saca un respaldo ahora (docs/respaldos.md)
	$(COMPOSE) exec -T respaldo respaldar

respaldo-pruebas: ## Respaldo, prueba de restauración, restaurar y copia externa cifrada (contra `make dev`)
	./infra/respaldo/pruebas.sh

carga: ## Prueba de carga con varias empresas en un proyecto aparte que se borra al terminar (nunca en producción)
	./infra/carga/correr.sh

modulo: ## Crea un módulo con la plantilla: make modulo NOMBRE=productos DESCRIPCION="…"
	./backend/scripts/estructurar-modulo.sh "$(NOMBRE)" "$(DESCRIPCION)"

ci: backend-lint backend-pruebas esquema-pruebas verificar-rls comparar-diseno respaldo-pruebas frontend-check frontend-build e2e ## Lo mismo que el CI, en local (con `make dev` arriba)

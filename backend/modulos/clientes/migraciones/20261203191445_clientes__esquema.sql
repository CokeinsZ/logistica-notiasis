-- Módulo `clientes` · el cliente de cada empresa, por su celular (CLI-01).
-- Dueño: backend/modulos/clientes. Solo este módulo escribe en el esquema `clientes`. Igual a
-- docs/diseno/esquema.sql. Las marcas (CLI-04) y las solicitudes del titular (CLI-06) llegan en sus fases.

CREATE SCHEMA clientes;

-- Un cliente por celular dentro de cada empresa, con el prefijo de su país (ADR 0014). El nombre es el
-- del último pedido que lo trajo. Cada empresa es responsable de sus datos: un cliente nunca se cruza
-- con otra empresa. Al anonimizar quedan sin celular ni nombre.
CREATE TABLE clientes.cliente (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  telefono        nucleo.telefono,
  nombre          text CHECK (length(nombre) <= 200),
  creado_en       timestamptz NOT NULL DEFAULT now(),
  actualizado_en  timestamptz NOT NULL DEFAULT now(),
  anonimizado_en  timestamptz,
  CONSTRAINT cliente_empresa_uk          UNIQUE (empresa_id, id),
  CONSTRAINT cliente_telefono_uk         UNIQUE (empresa_id, telefono),
  CONSTRAINT cliente_anonimizado_ck      CHECK ((anonimizado_en IS NULL) = (telefono IS NOT NULL)),
  CONSTRAINT cliente_anonimizado_dato_ck CHECK (anonimizado_en IS NULL OR nombre IS NULL)
);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON clientes.cliente
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('clientes.cliente');

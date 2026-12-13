-- Módulo `productos` · catálogo de cada empresa (PRO-01 a PRO-03, PRO-05): productos con sus IDs de Dropi,
-- precios por cantidad con vigencia y proveedores. Dueño: backend/modulos/productos. Igual a
-- docs/diseno/esquema.sql. El costo (PRO-06) llega en la fase 9.

CREATE SCHEMA productos;

CREATE TABLE productos.proveedor (
  id              bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre          text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 120),
  id_externo      text CHECK (length(id_externo) <= 40),
  ciudad_bodega   text CHECK (length(ciudad_bodega) <= 80),
  contacto        text CHECK (length(contacto) <= 200),
  notas           text CHECK (length(notas) <= 1000),
  activo          boolean NOT NULL DEFAULT true,
  version         integer NOT NULL DEFAULT 1,
  creado_en       timestamptz NOT NULL DEFAULT now(),
  actualizado_en  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT proveedor_empresa_uk UNIQUE (empresa_id, id)
);
CREATE UNIQUE INDEX proveedor_nombre_uk ON productos.proveedor (empresa_id, nucleo.normalizar(nombre));

CREATE TABLE productos.producto (
  id                bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id        bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre            text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 200),   -- nombre exacto como sale en Dropi
  especificaciones  text CHECK (length(especificaciones) <= 5000),
  proveedor_id      bigint,
  activo            boolean NOT NULL DEFAULT true,
  version           integer NOT NULL DEFAULT 1,
  creado_en         timestamptz NOT NULL DEFAULT now(),
  actualizado_en    timestamptz NOT NULL DEFAULT now(),
  actualizado_por   bigint,
  CONSTRAINT producto_empresa_uk    UNIQUE (empresa_id, id),
  CONSTRAINT producto_proveedor_fk  FOREIGN KEY (empresa_id, proveedor_id) REFERENCES productos.proveedor (empresa_id, id),
  CONSTRAINT producto_autor_fk      FOREIGN KEY (empresa_id, actualizado_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);
CREATE UNIQUE INDEX producto_nombre_uk  ON productos.producto (empresa_id, nucleo.normalizar(nombre));
CREATE INDEX producto_busqueda_trgm     ON productos.producto USING gin (nucleo.normalizar(nombre) gin_trgm_ops);

-- IDs de Dropi: el catálogo de Dropi es uno solo, así que el mismo ID puede venderlo otra empresa. En la
-- fase 4 pasan a ser de cada cuenta de Dropi (ADR 0014).
CREATE TABLE productos.id_externo (
  empresa_id   bigint NOT NULL REFERENCES empresas.empresa (id),
  id_externo   bigint NOT NULL CHECK (id_externo > 0),
  producto_id  bigint NOT NULL,
  PRIMARY KEY (empresa_id, id_externo),
  CONSTRAINT id_externo_producto_fk FOREIGN KEY (empresa_id, producto_id)
    REFERENCES productos.producto (empresa_id, id) ON DELETE CASCADE
);
CREATE INDEX id_externo_producto_idx ON productos.id_externo (producto_id);

-- Precio por cantidad (x1, x2, x3…) con vigencia: al cambiarlo, el anterior termina el día anterior y la
-- alerta de precio (fase 5) compara cada pedido con el precio de su fecha.
CREATE TABLE productos.precio (
  id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id   bigint NOT NULL REFERENCES empresas.empresa (id),
  producto_id  bigint NOT NULL,
  cantidad     smallint NOT NULL CHECK (cantidad BETWEEN 1 AND 20),
  precio       nucleo.dinero NOT NULL CHECK (precio > 0),
  vigencia     daterange NOT NULL,
  creado_por   bigint,
  creado_en    timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT precio_producto_fk  FOREIGN KEY (empresa_id, producto_id) REFERENCES productos.producto (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT precio_autor_fk     FOREIGN KEY (empresa_id, creado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT precio_vigencia_ck  CHECK (NOT isempty(vigencia) AND NOT lower_inf(vigencia)),
  CONSTRAINT precio_sin_solape   EXCLUDE USING gist (producto_id WITH =, cantidad WITH =, vigencia WITH &&)
);

-- El precio de un producto para una cantidad en una fecha (NULL si no tiene).
CREATE FUNCTION productos.precio_en(p_producto bigint, p_cantidad integer, p_fecha date) RETURNS bigint
  LANGUAGE sql STABLE PARALLEL SAFE
  RETURN (SELECT pr.precio FROM productos.precio pr
          WHERE pr.producto_id = p_producto AND pr.cantidad = p_cantidad AND pr.vigencia @> p_fecha);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON productos.proveedor
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON productos.producto
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('productos.proveedor');
CALL nucleo.aislar_por_empresa('productos.producto');
CALL nucleo.aislar_por_empresa('productos.id_externo');
CALL nucleo.aislar_por_empresa('productos.precio');

-- Módulo `reportes` · NOV-02 a NOV-05 (fase 12): el análisis de novedades de los pedidos que ya se borraron (retención
-- de 3 meses), sin datos personales ni textos de novedades, para que dé lo mismo antes y después del borrado. Los guarda
-- `notiasis borrar-pedidos-viejos` en la misma transacción. Los enviados de cada transportadora ya están en
-- `reportes.pedidos_borrados`. Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- Los pedidos enviados que pasaron por novedad, por el día de su creación, tienda, transportadora (como la escribe el
-- origen), el grupo en que quedaron, si se solucionó su última novedad (en Dropi o en el seguimiento) y si el equipo
-- les registró alguna gestión de novedad; con cuántas novedades tuvieron.
CREATE TABLE reportes.pedidos_con_novedad_borrados (
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha           date NOT NULL,
  fuente_id       bigint,
  transportadora  text NOT NULL,
  grupo           pedidos.grupo_estado NOT NULL,
  solucion        boolean NOT NULL,
  gestionado      boolean NOT NULL,
  pedidos         integer NOT NULL CHECK (pedidos > 0),
  novedades       integer NOT NULL CHECK (novedades > 0),
  CONSTRAINT pedidos_con_novedad_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, transportadora, grupo, solucion, gestionado),
  CONSTRAINT pedidos_con_novedad_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id)
);

-- Lo mismo por motivo: cada pedido cuenta en cada motivo que tuvo, con las novedades de ese motivo y si se solucionó la
-- última de ellas. `motivo`: el nombre que tenía (NULL: ninguna regla lo reconoció); `con_texto`: si la transportadora
-- dijo algo (con NULL en `motivo`, «otros» o «sin texto»).
CREATE TABLE reportes.motivos_de_novedad_borrados (
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha           date NOT NULL,
  fuente_id       bigint,
  transportadora  text NOT NULL,
  motivo          text,
  con_texto       boolean NOT NULL,
  grupo           pedidos.grupo_estado NOT NULL,
  solucion        boolean NOT NULL,
  gestionado      boolean NOT NULL,
  pedidos         integer NOT NULL CHECK (pedidos > 0),
  novedades       integer NOT NULL CHECK (novedades > 0),
  CONSTRAINT motivos_de_novedad_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, transportadora, motivo, con_texto, grupo, solucion, gestionado),
  CONSTRAINT motivos_de_novedad_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id)
);

CALL nucleo.aislar_por_empresa('reportes.pedidos_con_novedad_borrados');
CALL nucleo.aislar_por_empresa('reportes.motivos_de_novedad_borrados');

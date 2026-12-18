-- Módulo `cortes` · la tienda de trabajo (17/12/2026): un corte de gestión guarda sus filas (por persona, «Sin
-- marcar» y «Equipo») de todas las tiendas (`fuente_id` NULL) y también las de cada tienda (la fuente de pedidos de
-- `pedidos.v_fuente`: una cuenta de Dropi), para verlo con una tienda elegida. Los cortes tomados antes solo tienen
-- las de todas. Dueño: backend/modulos/cortes. Igual a docs/diseno/esquema.sql.

ALTER TABLE cortes.corte_persona ADD COLUMN fuente_id bigint;
ALTER TABLE cortes.corte_persona DROP CONSTRAINT corte_persona_uk;
ALTER TABLE cortes.corte_persona
  ADD CONSTRAINT corte_persona_uk UNIQUE NULLS NOT DISTINCT (corte_id, fuente_id, fila, usuario_id),
  ADD CONSTRAINT corte_persona_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

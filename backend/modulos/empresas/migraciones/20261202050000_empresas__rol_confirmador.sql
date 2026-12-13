-- 02/12/2026: una empresa tiene dos roles, Administrador y Confirmador (antes «operador»), y un solo
-- perfil inicial (docs/diseno/acceso-y-empresas.md §3). Los valores por omisión de las columnas
-- siguen al nuevo nombre (PostgreSQL guarda el valor del enum, no el texto).
ALTER TYPE empresas.rol RENAME VALUE 'operador' TO 'confirmador';

CREATE OR REPLACE FUNCTION empresas.sembrar_perfiles() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  INSERT INTO empresas.perfil (empresa_id, nombre, descripcion, permisos) VALUES
    (NEW.id, 'Confirmador',
     'Mi día: confirmar pedidos, contactar clientes por novedades y anticipos, y editar envíos.',
     '{gestionar_pedidos,ver_pedidos,ver_clientes,editar_envios,gestionar_seguimiento}');
  RETURN NEW;
END $$;

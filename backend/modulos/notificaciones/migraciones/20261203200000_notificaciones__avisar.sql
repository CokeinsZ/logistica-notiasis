-- Módulo `notificaciones` · avisar a varias personas sin poder leer sus avisos.
--
-- Los avisos con clave no se repiten (`ON CONFLICT (usuario_id, clave) DO NOTHING`), pero PostgreSQL exige
-- que la fila de un `INSERT … ON CONFLICT` cumpla también la política de lectura (`propios`: solo la persona
-- destinataria o la plataforma). El worker, con el alcance de sistema de una empresa, no la cumple y no podía
-- avisar a los administradores (pausas y tokens de Dropi). Esta función corre con los permisos del dueño, pero
-- exige lo mismo que la política `crear`: el aviso es de la empresa de la transacción, o se avisa desde la
-- plataforma.
CREATE FUNCTION notificaciones.avisar(
  p_empresa   bigint,
  p_usuarios  bigint[],
  p_tipo      notificaciones.tipo_aviso,
  p_titulo    text,
  p_detalle   text,
  p_enlace    text,
  p_clave     text
) RETURNS void
  LANGUAGE plpgsql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
  IF NOT (coalesce(p_empresa = nucleo.empresa_actual(), false) OR nucleo.es_plataforma()) THEN
    RAISE EXCEPTION 'el aviso no es de la empresa de la transacción' USING ERRCODE = '42501';
  END IF;
  INSERT INTO notificaciones.aviso (empresa_id, usuario_id, tipo, titulo, detalle, enlace, clave)
  SELECT p_empresa, d, p_tipo, p_titulo, p_detalle, p_enlace, p_clave FROM unnest(p_usuarios) AS d
  ON CONFLICT (usuario_id, clave) DO NOTHING;
END
$$;

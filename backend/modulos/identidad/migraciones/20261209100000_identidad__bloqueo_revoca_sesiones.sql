-- ASVS 7.4.2 · Bloquear una cuenta (de toda la plataforma) revoca sus sesiones abiertas: si después se
-- desbloquea, no reviven. Es un disparador para que valga también cuando operación la bloquea a mano en la base.
CREATE FUNCTION identidad.revocar_sesiones_de_cuenta_bloqueada() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  UPDATE identidad.sesion SET revocada_en = now()
   WHERE usuario_id = NEW.id AND revocada_en IS NULL;
  RETURN NULL;
END
$$;

CREATE TRIGGER revocar_sesiones_al_bloquear AFTER UPDATE OF estado ON identidad.usuario
  FOR EACH ROW WHEN (NEW.estado = 'bloqueada' AND OLD.estado IS DISTINCT FROM 'bloqueada')
  EXECUTE FUNCTION identidad.revocar_sesiones_de_cuenta_bloqueada();

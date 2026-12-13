import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { Campo, Dialogo, Mensaje } from '@compartido/ui';

import { editarCuenta, type ConfiguracionDeCuenta, type Cuenta } from './consultas';

/** Los minutos de cada estrategia, con su texto y sus límites (los de la base). */
const MINUTOS: { campo: keyof ConfiguracionDeCuenta; texto: string; min: number; max: number }[] = [
  { campo: 'nuevos_dia_min', texto: 'Pedidos nuevos, de día', min: 1, max: 60 },
  { campo: 'nuevos_noche_min', texto: 'Pedidos nuevos, de noche', min: 5, max: 240 },
  { campo: 'cambios_dia_min', texto: 'Cambios de estado, de día', min: 2, max: 60 },
  { campo: 'cambios_noche_min', texto: 'Cambios de estado, de noche', min: 5, max: 240 },
  { campo: 'pendientes_dia_min', texto: 'Pendientes de confirmar, de día', min: 1, max: 60 },
];

/** DRO-02 · Cambiar una cuenta: nombre, token, si sincroniza, el historial y cada cuánto corre cada
 * estrategia. Guardarla quita la pausa por fallas; con un token nuevo, se vuelve a probar. */
export function FormularioCuenta({ cuenta, alCerrar }: { cuenta: Cuenta; alCerrar: () => void }) {
  const [nombre, setNombre] = useState(cuenta.nombre);
  const [token, setToken] = useState('');
  const [activa, setActiva] = useState(cuenta.activa);
  const [historial, setHistorial] = useState(cuenta.historial_desde ?? '');
  const [configuracion, setConfiguracion] = useState<ConfiguracionDeCuenta>(cuenta.configuracion);
  const guardado = useCambio(editarCuenta, ['dropi']);
  const de = (campo: string) => (guardado.error instanceof ErrorApi ? guardado.error.campo(campo) : undefined);
  const numero = (campo: keyof ConfiguracionDeCuenta, valor: string) => setConfiguracion({ ...configuracion, [campo]: Number(valor) });

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    const cuerpo = {
      version: cuenta.version,
      nombre,
      token: token.trim() || null,
      activa,
      historial_desde: historial || null,
      configuracion,
    };
    guardado.mutate({ id: cuenta.id, cuerpo }, { onSuccess: alCerrar });
  };

  return (
    <Dialogo titulo={`Editar ${cuenta.nombre}`} alCerrar={alCerrar}>
      <form onSubmit={enviar} aria-label="Cuenta de Dropi">
        <Campo etiqueta="Nombre de la cuenta" value={nombre} required minLength={2} maxLength={60}
          onChange={(e) => setNombre(e.target.value)} error={de('nombre')} />
        <Campo etiqueta="Token nuevo (opcional)" type="password" autoComplete="off" spellCheck={false} value={token}
          ayuda={`El actual termina en ${cuenta.token_final}. Pega uno nuevo solo si lo cambiaste en Dropi: se prueba en seguida.`}
          onChange={(e) => setToken(e.target.value)} error={de('token')} />
        <Campo etiqueta="Traer el historial desde (opcional)" type="date" value={historial}
          ayuda="Cambiarla vuelve a traer el historial desde ese día." onChange={(e) => setHistorial(e.target.value)}
          error={de('historial_desde')} />
        <label className="casilla">
          <input type="checkbox" checked={activa} onChange={(e) => setActiva(e.target.checked)} />
          Sincroniza (si la desactivas, sus pedidos dejan de actualizarse)
        </label>
        <fieldset className="minutos">
          <legend>Cada cuántos minutos</legend>
          {MINUTOS.map((m) => (
            <Campo key={m.campo} etiqueta={m.texto} type="number" min={m.min} max={m.max} required value={configuracion[m.campo]}
              onChange={(e) => numero(m.campo, e.target.value)} error={de(m.campo)} />
          ))}
          <Campo etiqueta="El día empieza a las (hora)" type="number" min={0} max={23} required value={configuracion.dia_desde}
            onChange={(e) => numero('dia_desde', e.target.value)} error={de('dia_desde')} />
          <Campo etiqueta="El día termina a las (hora)" type="number" min={1} max={24} required value={configuracion.dia_hasta}
            onChange={(e) => numero('dia_hasta', e.target.value)} error={de('dia_hasta')} />
        </fieldset>
        <p className="pequeno">Las horas son las del país de la cuenta. De noche no se traen los pendientes y la conciliación corre una vez.</p>
        <div className="acciones">
          <button type="submit" className="boton primario" disabled={guardado.isPending}>
            Guardar
          </button>
          <button type="button" className="boton" onClick={alCerrar}>
            Cancelar
          </button>
        </div>
        <Mensaje error={guardado.error} />
      </form>
    </Dialogo>
  );
}

import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi } from '@compartido/api/cliente';
import { dia } from '@compartido/formato/fecha';
import { Campo, CampoLista, Dialogo, Mensaje } from '@compartido/ui';

import { conectarCuenta, useCuentas, usePaises, type Cuenta } from './consultas';

type Paso = 'cuenta' | 'token' | 'historial' | 'prueba';

/** Los campos de cada paso: un error de la API lleva al paso de su campo. */
const PASO_DE_CAMPO: Record<string, Paso> = { nombre: 'cuenta', pais: 'cuenta', token: 'token', historial_desde: 'historial' };

/** El resultado de la prueba del token de una cuenta, mientras llega y cuando llega. */
export function ResultadoDePrueba({ cuenta }: { cuenta: Cuenta }) {
  if (!cuenta.prueba) {
    return (
      <p className="cargando" role="status">
        Probando el token con Dropi…
      </p>
    );
  }
  return (
    <p className={cuenta.prueba.ok ? 'mensaje bien' : 'mensaje error'} role="status">
      {cuenta.prueba.ok ? 'Conexión correcta: Dropi respondió.' : cuenta.prueba.detalle}
    </p>
  );
}

/** DRO-01, DRO-05 y DRO-14 · Conectar una cuenta de Dropi en tres pasos: país y nombre, el token y desde
 * cuándo traer el historial. Al terminar, el token se prueba en seguida y el resultado aparece aquí. */
export function AsistenteDeCuenta({ alCerrar }: { alCerrar: () => void }) {
  const paises = usePaises(true);
  const [paso, setPaso] = useState<Paso>('cuenta');
  const [nombre, setNombre] = useState('');
  const [pais, setPais] = useState('CO');
  const [token, setToken] = useState('');
  const [historial, setHistorial] = useState('');
  const [creada, setCreada] = useState<number | null>(null);
  const conectar = useCambio(conectarCuenta, ['dropi']);
  const cuentas = useCuentas(creada !== null, true);
  const cuenta = cuentas.data?.find((c) => c.id === creada) ?? null;
  const de = (campo: string) => (conectar.error instanceof ErrorApi ? conectar.error.campo(campo) : undefined);
  const elegido = paises.data?.find((p) => p.codigo === pais);

  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    if (paso === 'cuenta') return setPaso('token');
    if (paso === 'token') return setPaso('historial');
    conectar.mutate(
      { nombre, pais, token, historial_desde: historial || null },
      {
        onSuccess: (c) => {
          setCreada(c.id);
          setToken('');
          setPaso('prueba');
        },
        onError: (error) => {
          const campo = error instanceof ErrorApi ? error.problema.errores?.[0]?.campo : undefined;
          if (campo && PASO_DE_CAMPO[campo]) setPaso(PASO_DE_CAMPO[campo]);
        },
      },
    );
  };

  return (
    <Dialogo titulo="Conectar una cuenta de Dropi" alCerrar={alCerrar}>
      {paso === 'prueba' ? (
        <>
          <p>La cuenta quedó conectada. El token se guardó cifrado y no se vuelve a mostrar.</p>
          {cuenta && <ResultadoDePrueba cuenta={cuenta} />}
          {cuenta?.prueba?.ok === false && (
            <p className="pequeno">Revisa que el token esté completo y vigente; puedes cambiarlo en «Editar».</p>
          )}
          {cuenta?.prueba?.ok && (
            <p className="pequeno">
              Los pedidos empiezan a llegar en un par de minutos
              {cuenta.historial_desde ? `, y el historial desde el ${dia(cuenta.historial_desde)} se trae poco a poco.` : '.'}
            </p>
          )}
          <div className="acciones">
            <button type="button" className="boton primario" onClick={alCerrar}>
              Listo
            </button>
          </div>
        </>
      ) : (
        <form onSubmit={enviar} aria-label="Conectar cuenta de Dropi">
          <p className="pequeno" aria-live="polite">
            Paso {paso === 'cuenta' ? 1 : paso === 'token' ? 2 : 3} de 3
          </p>
          {paso === 'cuenta' && (
            <>
              <CampoLista etiqueta="País de la cuenta" value={pais} onChange={(e) => setPais(e.target.value)} error={de('pais')}
                ayuda={elegido ? `Moneda ${elegido.moneda} · hora de ${elegido.zona_horaria}` : undefined}>
                {(paises.data ?? [{ codigo: 'CO', nombre: 'Colombia', moneda: 'COP', zona_horaria: 'America/Bogota' }]).map((p) => (
                  <option key={p.codigo} value={p.codigo}>
                    {p.nombre}
                  </option>
                ))}
              </CampoLista>
              <Campo etiqueta="Nombre de la cuenta" ayuda="Para reconocerla aquí (ej: Tienda principal)." value={nombre} required
                minLength={2} maxLength={60} autoFocus onChange={(e) => setNombre(e.target.value)} error={de('nombre')} />
            </>
          )}
          {paso === 'token' && (
            <Campo etiqueta="Token de integración" type="password" autoComplete="off" spellCheck={false} required autoFocus
              ayuda="Cópialo de Dropi, en las integraciones de tu cuenta, y pégalo completo. Se guarda cifrado y nunca se vuelve a mostrar."
              value={token} onChange={(e) => setToken(e.target.value)} error={de('token')} />
          )}
          {paso === 'historial' && (
            <Campo etiqueta="Traer el historial desde (opcional)" type="date" value={historial} autoFocus
              ayuda="Los pedidos desde ese día se traen poco a poco, sin frenar los de hoy. Vacío: solo desde hoy."
              onChange={(e) => setHistorial(e.target.value)} error={de('historial_desde')} />
          )}
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={conectar.isPending}>
              {paso === 'historial' ? 'Conectar y probar' : 'Siguiente'}
            </button>
            {paso !== 'cuenta' && (
              <button type="button" className="boton" onClick={() => setPaso(paso === 'historial' ? 'token' : 'cuenta')}>
                Atrás
              </button>
            )}
            <button type="button" className="boton" onClick={alCerrar}>
              Cancelar
            </button>
          </div>
          <Mensaje error={conectar.error} />
        </form>
      )}
    </Dialogo>
  );
}

import { useState } from 'react';

import { aUnidadMenor, dinero } from '@compartido/formato/dinero';
import { Campo } from '@compartido/ui';

import type { MedidasDeLogistica } from '../consultas';
import { decimal, porcentajeDe } from '../formato';
import { Indicador, tonoDe } from '../Indicador';
import { errorDeMonto, errorDePorcentaje, leerNumero, paraElCampo } from '../numeros';
import { simular } from './simulador';

/** El % de devolución de los que ya terminaron, con un decimal (el que se propone). */
function devolucionReal(t: MedidasDeLogistica): string {
  const terminados = t.entregados + t.devueltos + t.perdidos;
  return terminados > 0 ? paraElCampo((t.devueltos * 100) / terminados, 1) : '';
}

/** CAJ-04 · El simulador de utilidad de un producto con sus pedidos confirmados del periodo (con `ver_valores`). Lo
 * escrito no se guarda. */
export function SimuladorDeProducto({ total, moneda }: { total: MedidasDeLogistica; moneda: string }) {
  const [facturacion, setFacturacion] = useState('');
  const [publicidad, setPublicidad] = useState('');
  const [administrativos, setAdministrativos] = useState('');
  const [devolucion, setDevolucion] = useState(() => devolucionReal(total));
  const escrito = (texto: string) => leerNumero(texto) || 0;
  const monto = (texto: string) => aUnidadMenor(escrito(texto), moneda);
  const r = simular(
    {
      confirmados: total.confirmados,
      devueltos: total.devueltos,
      en_curso: total.en_curso,
      valor: total.valor ?? 0,
      ganancia_de_entregados: total.ganancia_de_entregados ?? 0,
      devoluciones_cobradas: total.devoluciones_cobradas ?? 0,
      ganancia_en_curso: total.ganancia_en_curso ?? 0,
      fletes_en_curso: total.fletes_en_curso ?? 0,
    },
    {
      facturacion: monto(facturacion),
      publicidad: monto(publicidad),
      administrativos: monto(administrativos),
      devolucion: Math.min(escrito(devolucion), 100),
    },
  );
  const ver = (valor: number) => dinero(Math.round(valor) + 0, moneda);
  const comun = { inputMode: 'decimal', autoComplete: 'off', placeholder: '0' } as const;
  return (
    <>
      <h4 id="titulo-simulador">Simulador de utilidad</h4>
      <p className="pequeno">
        Cuánto dejarían estos pedidos cuando terminen los que siguen en curso, con lo que gastaste en el producto. No se guarda.
      </p>
      <div className="calculadora-campos" role="group" aria-labelledby="titulo-simulador">
        <Campo
          {...comun}
          etiqueta={`Facturación (${moneda})`}
          ayuda="Lo que sumaron todos los pedidos que entraron."
          value={facturacion}
          error={errorDeMonto(facturacion)}
          onChange={(e) => setFacturacion(e.target.value)}
        />
        <Campo
          {...comun}
          etiqueta={`Publicidad (${moneda})`}
          value={publicidad}
          error={errorDeMonto(publicidad)}
          onChange={(e) => setPublicidad(e.target.value)}
        />
        <Campo
          {...comun}
          etiqueta={`Costos administrativos (${moneda})`}
          value={administrativos}
          error={errorDeMonto(administrativos)}
          onChange={(e) => setAdministrativos(e.target.value)}
        />
        <Campo
          {...comun}
          etiqueta="% de devolución esperado"
          ayuda="De los confirmados. Empieza con el de los que ya terminaron."
          value={devolucion}
          error={errorDePorcentaje(devolucion)}
          onChange={(e) => setDevolucion(e.target.value)}
        />
      </div>
      <div className="indicadores" role="group" aria-label="Resultado del simulador">
        <Indicador titulo="Utilidad" valor={ver(r.utilidad)} tono={tonoDe(Math.round(r.utilidad))} detalle="ganancia − devoluciones − costos" />
        <Indicador titulo="Sobre la inversión" valor={porcentajeDe(r.sobreLaInversion)} detalle="utilidad ÷ publicidad y administrativos" />
        <Indicador titulo="Ganancia esperada" valor={ver(r.ganancia)} detalle="lo entregado y lo que se entregaría" />
        <Indicador
          titulo="Devoluciones esperadas"
          valor={ver(r.devoluciones)}
          detalle={`se devolverían ${decimal(r.porDevolver)} de los ${total.en_curso} en curso`}
        />
        <Indicador titulo="% de confirmación" valor={porcentajeDe(r.confirmacion)} detalle="valor confirmado ÷ facturación" />
      </div>
    </>
  );
}

import { Link } from 'react-router';

export function NoEncontrada() {
  return (
    <div className="vacio">
      Esta sección no existe. <Link to="/app/">Ir al inicio</Link>
    </div>
  );
}

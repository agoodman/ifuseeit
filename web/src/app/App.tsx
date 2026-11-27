import { useEffect, useState } from 'react';
import { dataWorker } from '../worker/client';

export function App() {
  const [version, setVersion] = useState<string>('…');
  useEffect(() => {
    dataWorker().version().then(setVersion);
  }, []);
  return (
    <div className="app">
      <header className="titlebar">
        <h1 className="titlebar__title">IFU See It</h1>
      </header>
      <main className="content">ifu-core {version}</main>
    </div>
  );
}

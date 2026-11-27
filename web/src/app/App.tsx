import { useEffect } from 'react';
import { TitleBar } from '../components/TitleBar';
import { clearOpenedFromBrowse, useRoute } from '../lib/router';
import { initWasm } from '../wasm';
import { BrowseView } from '../views/BrowseView';
import { DatasetView } from '../views/DatasetView';
import { useApp } from './store';

export function App() {
  const route = useRoute();
  const loadCatalog = useApp((s) => s.loadCatalog);
  const refreshCache = useApp((s) => s.refreshCache);

  useEffect(() => {
    // The main thread uses wasm for stateless drawing helpers.
    void initWasm();
    void loadCatalog();
    void refreshCache();
  }, [loadCatalog, refreshCache]);

  useEffect(() => {
    if (route.name === 'browse') clearOpenedFromBrowse();
    window.scrollTo(0, 0);
  }, [route.name]);

  return (
    <div className="app">
      <TitleBar route={route} />
      <main className="content">
        {route.name === 'browse' ? <BrowseView /> : <DatasetView key={route.id} id={route.id} />}
      </main>
    </div>
  );
}

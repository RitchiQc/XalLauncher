import React from "react";
import ReactDOM from "react-dom/client";
import { HashRouter } from "react-router-dom";
import App from "./App";
import { I18nProvider } from "./i18n";
import { LauncherProvider, useLauncher } from "./state/LauncherContext";
import "./styles.css";

function Root() {
  const { settings } = useLauncher();
  return <I18nProvider language={settings.language}><App /></I18nProvider>;
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode><HashRouter><LauncherProvider><Root /></LauncherProvider></HashRouter></React.StrictMode>,
);

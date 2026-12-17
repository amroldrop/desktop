import React from "react";
import { DropZoneWindow } from "./components/DropZoneWindow";
import { DashboardPage } from "./pages/DashboardPage";

export const App: React.FC = () => {
  if (typeof window !== "undefined" && window.location.hash === "#dropzone") {
    return <DropZoneWindow />;
  }
  return <DashboardPage />;
};

export default App;

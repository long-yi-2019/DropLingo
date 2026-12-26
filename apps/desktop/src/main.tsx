import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import App from './App'
import { bridge, libraryApi } from './bridge'
import './styles.css'

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App api={bridge} library={libraryApi} />
  </StrictMode>,
)

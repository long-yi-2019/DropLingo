import { useEffect, useState } from 'react'
import './calico.css'

const status = {
  idle: '休息中', translating: '翻译中', paused: '已暂停', done: '翻译已完成', error: '遇到问题',
}
export type CalicoState = keyof typeof status
const key = 'droplingo.calicoMotion'
function readMotion() {
  try { return localStorage.getItem(key) !== 'off' } catch { return true }
}

// Paths share a 52 × 36 pixel grid. Animate each joint inside its fixed SVG placement.
function Head({ sleeping, state }: { sleeping: boolean, state: CalicoState }) {
  const dozing = state === 'paused' || (sleeping && state !== 'error')
  return <g transform={sleeping ? 'translate(26 13)' : 'translate(14 1)'}>
    <g className="cat-head">
      <path d="M2 10V2H3V1H5V2H6V3H8V4H9V5H15V4H16V3H17V2H18V1H20V2H21V9H22V11H23V15H22V17H20V18H18V19H15V20H8V19H5V18H3V17H2V16H1V14H0V11H1V10Z"/>
      <g stroke="none">
        <path fill="#dcc0aa" d="M2 15H4V16H6V17H9V18H17V17H20V16H21V17H20V18H17V19H8V18H5V17H3V16H2Z"/>
        <path fill="#544549" d="M2 10H3V2H5V3H6V4H8V5H10V6H12V8H10V9H9V10H6V11H4V13H2Z"/>
        <path fill="#776468" d="M6 5H8V6H10V7H6ZM3 9H5V10H3Z"/>
        <path fill="#e98936" d="M13 6H16V5H17V4H18V3H19V2H20V9H21V12H19V11H17V9H15V8H13Z"/>
        <path fill="#ffc268" d="M14 6H17V5H19V7H17V8H15V7H14ZM20 9H21V11H20Z"/>
        <path fill="#f78780" d="M3 3H4V4H5V5H6V6H7V7H5V8H3ZM20 3V8H18V7H16V6H17V5H18V4H19V3Z"/>
        <path fill="#ffb3a0" d="M3 4H4V6H5V7H3ZM19 4H20V7H18V6H19Z"/>
        <path fill="#ffb69d" d="M4 14H7V15H4ZM18 14H21V15H18Z"/>
        {state === 'done' ? <path fill="#36262b" d="M6 13V12H7V11H9V12H10V13H9V12H7V13ZM16 13V12H17V11H19V12H20V13H19V12H17V13Z"/>
          : dozing ? <path fill="#36262b" d="M5 12H6V13H9V12H10V13H9V14H6V13H5ZM15 12H16V13H19V12H20V13H19V14H16V13H15Z"/>
            : <g className="cat-eyes">
              <path fill="#2d2026" d="M7 10H10V14H7ZM17 10H20V14H17Z"/>
              <path fill="#fff9da" d="M8 10H9V11H8ZM18 10H19V11H18Z"/>
            </g>}
        <path fill="#e17466" d="M11 14H15V15H14V16H12V15H11Z"/>
        <path fill="#39262b" d="M10 16H12V15H13V16H15V17H13V16H12V17H10Z"/>
      </g>
      <path d="M4 14H-1M5 16H1M20 14H24M20 16H23" fill="none" strokeWidth=".7"/>
    </g>
  </g>
}

function Kitten({ sleeping, state }: { sleeping: boolean, state: CalicoState }) {
  return <svg className={sleeping ? 'calico-night' : 'calico-day'} viewBox="0 0 52 36"
    aria-hidden="true" shapeRendering="crispEdges" fill="#fff6e7" stroke="#302127" strokeWidth="1.4" strokeLinejoin="round">
    {sleeping ? <>
      <g className="cat-back">
        <path d="M4 30V24H5V21H7V19H10V17H14V16H23V17H27V18H31V21H33V31Z"/>
        <path fill="#e9913c" stroke="none" d="M6 25V21H8V19H11V18H15V17H21V20H18V23H14V22H11V25Z"/>
        <path fill="#524348" stroke="none" d="M5 24H9V27H12V30H5ZM19 17H23V18H26V20H28V23H23V21H21V19H19Z"/>
        <path fill="#fabc69" stroke="none" d="M9 20H12V19H15V18H17V20H14V21H9Z"/>
      </g>
      <path d="M12 27H16V25H20V24H23V25H25V27H26V31H32V34H12Z"/>
      <path fill="#544549" stroke="none" d="M17 27V26H20V25H23V26H24V27H25V30H21V29H19V27Z"/>
      <path d="M27 35V32H28V31H34V32H35V35Z"/>
    </> : <>
      <g className="cat-back">
        <path d="M12 32V28H13V24H15V22H17V20H20V17H31V21H33V26H34V33Z"/>
        <path stroke="none" fill="#eda04c" d="M14 26V24H16V22H18V20H22V24H20V27H16V29H14ZM29 20H32V25H30V24H28V22H29Z"/>
        <path stroke="none" fill="#55454a" d="M19 21H21V19H25V22H23V23H20ZM15 27H17V25H19V29H15Z"/>
      </g>
      <path d="M14 32V29H15V27H17V26H21V27H22V28H23V32H26V35H15Z"/>
      <path d="M23 25V31H22V34H23V35H28V32H27V28"/>
      <path d="M16 31H20V30H22V33H19Z" stroke="none" fill="#e2c4a7"/>
    </>}
    <g className="cat-paw">
      {sleeping ? <path d="M39 35V32H40V31H45V32H46V35Z"/> :
        <path d="M29 27V34H30V35H35V32H34V26H33"/>}
      <path stroke="#dbb9a2" strokeWidth="1" d={sleeping ? 'M42 33V35M44 33V35' : 'M31 33V35M33 33V35'} />
    </g>
    <g transform={sleeping ? 'translate(0 0)' : 'translate(6 0)'}>
      <g className="cat-tail">
        <path d="M5 25H8V27H9V29H12V30H18V29H21V30H23V33H22V34H20V35H8V34H5V33H4V31H3V27H4V26H5Z" fill="#ef9c47"/>
        <path stroke="none" fill="#524348" d="M4 27H8V29H10V31H8V33H6V32H5V31H4ZM15 31H18V34H15Z"/>
        <path stroke="none" fill="#ffc87e" d="M10 31H14V32H10ZM9 32H11V33H9Z"/>
        <path stroke="none" fill="#fff4de" d="M19 30H21V31H22V33H20V34H19Z"/>
      </g>
    </g>
    <Head sleeping={sleeping} state={state}/>
  </svg>
}

export function Calico({ state = 'idle' }: { state?: CalicoState }) {
  const [enabled, setEnabled] = useState(readMotion)
  const [query] = useState(() => window.matchMedia?.('(prefers-reduced-motion: reduce)'))
  const [reduced, setReduced] = useState(query?.matches ?? false)
  useEffect(() => {
    if (!query) return
    const update = () => setReduced(query.matches)
    update()
    query.addEventListener('change', update)
    return () => query.removeEventListener('change', update)
  }, [query])

  function toggle() {
    if (reduced) return
    setEnabled(!enabled)
    try { localStorage.setItem(key, enabled ? 'off' : 'on') } catch { /* Keep this session's choice. */ }
  }

  const hint = reduced ? '已跟随系统减少动态效果' : enabled ? '点击关闭动画' : '点击开启动画'
  return <div className="calico">
    <button type="button" className="cat-motion" data-state={state} aria-label="三花猫动画"
      aria-pressed={enabled && !reduced} aria-disabled={reduced} title={status[state] + ' · ' + hint} onClick={toggle}>
      <Kitten sleeping state={state}/>
      <Kitten sleeping={false} state={state}/>
    </button>
  </div>
}

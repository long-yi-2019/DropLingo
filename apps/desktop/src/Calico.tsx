// Pixel artwork kept in the fixed sidebar footer. Two poses, no animation timer.
function Kitten({ sleeping }: { sleeping?: boolean }) {
  return <svg className={sleeping ? 'calico-night' : 'calico-day'} viewBox="0 0 46 32"
    xmlns="http://www.w3.org/2000/svg" shapeRendering="crispEdges" fill="#fff0d9" stroke="#37272a"
    strokeWidth={1.2} strokeLinejoin="round">
    {sleeping ? <>
      <path d="M4 29V24H5V21H7V19H9V17H13V15H22V16H26V18H29V23H33V29H30V31H7V30H5Z"/>
      <path fill="#e99544" stroke="none" d="M6 22H8V19H10V18H14V16H19V19H17V22H13V24H7Z"/>
      <path fill="#4d3e41" stroke="none" d="M18 16H22V17H26V23H23V22H20V20H18ZM5 24H9V28H5Z"/>
      <path d="M5 25V28H8V29H13V27H23V28H25V30H23V31H6V30H4V25Z" fill="#e99544"/>
      <path fill="#4d3e41" stroke="none" d="M11 28H15V31H11ZM18 27H21V31H18Z"/>
    </> : <>
      <path d="M15 30H9V29H7V26H6V24H8V22H11V24H12V26H16V19H18V16H32V22H34V29H32V31H15Z"/>
      <path fill="#ee9e4c" stroke="none" d="M17 19H21V23H19V26H16ZM30 20H32V22H34V26H30Z"/>
      <path fill="#493739" stroke="none" d="M7 24H11V27H13V29H9V27H7ZM17 24H20V27H17Z"/>
      <path d="M22 24V29M29 25V29M25 29V31" fill="none"/>
    </>}
    <g transform={sleeping ? 'translate(24 13)' : 'translate(15 0)'}>
      <path d="M1 6V2H2V1H4V3H6V5H12V4H14V2H16V1H17V9H18V11H19V14H17V16H14V17H6V16H3V15H1V13H0V9H1Z" />
      <path fill="#524548" stroke="none" d="M1 9H2V3H4V4H5V5H7V6H9V8H7V10H5V11H2Z"/>
      <path fill="#ec9946" stroke="none" d="M11 5H14V4H15V3H17V9H16V10H13V8H11Z"/>
      <path fill="#f49a92" stroke="none" d="M2 3V7H5V6H4V4ZM16 3V7H14V5Z"/>
      <path d={sleeping ? 'M4 11V12H7V11M13 11V12H16V11' : 'M6 10V13M15 10V13'} strokeWidth={sleeping ? 1 : 2} fill="none"/>
      <path d="M9 13H12V14H11V15H10V14H9Z" stroke="none" fill="#d66e66"/>
      <path d="M3 13H-1M4 15H0M16 13H20M16 15H19" strokeWidth={0.7}/>
    </g>
    {sleeping && <path d="M25 30V29H30V31H25ZM35 31V29H40V31Z"/>}
  </svg>
}

export function Calico() {
  return <div className="calico" aria-hidden="true"><Kitten sleeping /><Kitten /></div>
}

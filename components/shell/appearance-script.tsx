import {
  ACCENT_VALUES,
  BACKGROUNDS_DARK,
  BACKGROUNDS_LIGHT,
  DEFAULT_APPEARANCE,
  FONT_STACKS,
  TEXT_SCALES,
} from "@/lib/appearance";

const config = {
  fallback: DEFAULT_APPEARANCE,
  accents: ACCENT_VALUES,
  dark: BACKGROUNDS_DARK,
  light: BACKGROUNDS_LIGHT,
  fonts: FONT_STACKS,
  textScales: TEXT_SCALES,
};

const source = `(function(){try{
var c=${JSON.stringify(config)};
var r=document.documentElement;
var v=Object.assign({},c.fallback,JSON.parse(localStorage.getItem("career-appearance")||"null")||{});
var dark=r.dataset.theme!=="light";
function ink(h){var x=String(h).replace("#","");if(x.length===3)x=x.split("").map(function(c){return c+c}).join("");var l=[0,2,4].map(function(i){var q=parseInt(x.slice(i,i+2),16)/255;return q<=0.03928?q/12.92:Math.pow((q+0.055)/1.055,2.4)});return 0.2126*l[0]+0.7152*l[1]+0.0722*l[2]>0.45?"#0a0a0b":"#fafafa"}
function set(n,x){if(x===null||x===undefined)r.style.removeProperty("--"+n);else r.style.setProperty("--"+n,x)}
if(v.accent==="mono"){set("accent",null);set("accent-ink",null);set("ring",null)}
else{var a=v.accent==="custom"?v.customAccent:((c.accents[v.accent]||{})[dark?"dark":"light"]||v.customAccent);set("accent",a);set("ring",a);set("accent-ink",ink(a))}
var p=(dark?c.dark:c.light)[v.background];
if(p){var m={canvas:"canvas",canvas2:"canvas-2",surface:"surface",raise:"raise",line:"line",lineStrong:"line-strong",ink:"ink",ink2:"ink-2",ink3:"ink-3",grid:"grid"};for(var k in p)set(m[k],p[k]);if(v.grid===false)set("grid","transparent")}
else if(v.grid===false){set("grid","transparent")}
r.style.setProperty("--font-app",c.fonts[v.font]||c.fonts.geist);
r.style.setProperty("--text-scale",String(c.textScales[v.textSize]||1));
r.dataset.textSize=v.textSize||"medium";
r.dataset.radius=v.radius||"sharp";
r.dataset.grain=v.grain===false?"off":"on";
}catch(e){}})();`;

export function AppearanceScript() {
  return <script dangerouslySetInnerHTML={{ __html: source }} />;
}

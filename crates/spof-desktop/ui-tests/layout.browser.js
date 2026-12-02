// Layout (#44): imagem de 3000px, tabela larga e <pre> longo não podem estourar o cartão.
//   PLAYWRIGHT=... CHROME=... node ui-tests/layout.browser.js [pasta-ui] [rotulo]  (SHOTS=pasta para screenshots)
// O sanitizador é trocado por identidade para exercitar só o CSS (width/style inline passam).
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright');
const path = require('path');
const UI = process.argv[2] ? path.resolve(process.argv[2]) : path.join(__dirname, '..', 'ui'), LABEL = process.argv[3] || 'after';
const SHOTS = process.env.SHOTS;
const wide = '<table border="1"><tr>' + Array.from({length:30},(_,i)=>`<th>Coluna ${i} com título comprido</th>`).join('') + '</tr><tr>' + Array.from({length:30},(_,i)=>`<td>valor ${i} bastante longo</td>`).join('') + '</tr></table>';
const summary = `<p>Resumo <b>da seção</b> com <a href="https://moodle.test/x">link</a></p>
<p><a href="https://moodle.test/apostila.pdf"><img class="icon" src="https://moodle.test/theme/image.php/boost/core/1/f/pdf" alt="PDF"> Apostila.pdf</a></p>
<ul><li>Item um</li><li>Item dois</li></ul>
<p><img src="https://moodle.test/big.png" width="3000" height="1200" style="width:3000px;height:1200px" alt="grande"></p>
${wide}
<pre>${'linha de código muito longa sem quebra '.repeat(30)}</pre>`;
const sections = [{id:1,name:'Semana 1',summary,activities:[{id:10,title:'Atividade',activity_type:'page',description:summary,url:null,local_file_path:null,is_submitted:false}]}];
(async()=>{
  const browser = await chromium.launch(process.env.CHROME ? {executablePath: process.env.CHROME} : {});
  const results = [];
  for (const w of [1280,1100]) {
    const page = await browser.newPage({viewport:{width:w,height:800}});
    const errs=[]; page.on('pageerror',e=>errs.push(String(e)));
    await page.route('https://moodle.test/big.png', async r => {
      const buf = Buffer.from(await page.evaluate(()=>{const c=document.createElement('canvas');c.width=3000;c.height=1200;const x=c.getContext('2d');x.fillStyle='#3a7';x.fillRect(0,0,3000,1200);x.fillStyle='#fff';x.font='200px sans-serif';x.fillText('3000px',100,600);return c.toDataURL('image/png').split(',')[1]}),'base64');
      r.fulfill({status:200,contentType:'image/png',body:buf});
    });
    await page.route('https://moodle.test/theme/image.php/**', async r => {
      r.fulfill({status:200,contentType:'image/svg+xml',body:'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" fill="#c2410c"/></svg>'});
    });
    await page.addInitScript((sections)=>{
      window.__TAURI__ = {core:{invoke: async (cmd)=>{
        switch(cmd){
          case 'get_course_details': return sections;
          case 'get_courses': return [{id:1,shortname:'TST',fullname:'Teste',is_muted:false}];
          case 'get_patch_notes_state': return {current_version:'0.5.0',featured:[],show:false};
          case 'get_patch_notes_history': return [];
          case 'get_app_version': return '0.5.0';
          default: return (cmd.startsWith('get_')||cmd.startsWith('search'))?[]:null;
        }}}, event:{listen: async()=>()=>{}}};
    }, sections);
    await page.goto('file://'+path.join(UI,'index.html'));
    await page.waitForTimeout(500);
    await page.evaluate(()=>{ window.SpofSanitize = { sanitizeMoodleHtml: (h) => h }; });
    await page.evaluate(()=>{ switchTab('courses'); cachedCourses=[{id:1,shortname:'TST',fullname:'Teste',is_muted:false}]; return openCourseDetail(1);});
    await page.waitForTimeout(1500);
    const m = await page.evaluate(()=>{
      const de=document.documentElement;
      const scrollers=[de,document.body,...document.querySelectorAll('main, .main-scroll, #main-scroll, .content, .tab-pane.active')];
      const hs = scrollers.map(e=>e.scrollWidth-e.clientWidth);
      let over=[];
      document.querySelectorAll('.section-summary, .activity-description').forEach(c=>{
        const cr=c.getBoundingClientRect();
        c.querySelectorAll('*').forEach(e=>{let a=e.parentElement,clipped=false;while(a&&a!==c){if(getComputedStyle(a).overflowX!=='visible'){clipped=true;break}a=a.parentElement} if(clipped)return; const r=e.getBoundingClientRect(); if(r.right>cr.right+1 && r.width>0) over.push(e.tagName+':'+Math.round(r.right-cr.right));});
      });
      // any element in the page extending beyond viewport
      let beyond=0; document.querySelectorAll('.course-sections-content *').forEach(e=>{let a=e.parentElement,cl=false;while(a&&a.id!=='course-sections-list'){if(getComputedStyle(a).overflowX!=='visible'){cl=true;break}a=a.parentElement} if(!cl&&e.getBoundingClientRect().right>innerWidth+1)beyond++;});
      const oversizedIcons = [...document.querySelectorAll('img[src*="/theme/image.php"]')].filter(i => { const r = i.getBoundingClientRect(); return r.width > 24 || r.height > 24 || r.width === 0; }).length;
      return {pageHScroll:Math.max(de.scrollWidth-innerWidth,0), anyScrollerOverflow:Math.max(...hs), overContainer:over.length, over:over.slice(0,5), beyondViewport:beyond, oversizedIcons, scrollables:[...document.querySelectorAll('.section-summary table, .section-summary pre')].map(e=>e.tagName+':'+e.scrollWidth+'>'+e.clientWidth), imgLoaded:[...document.images].filter(i=>i.src.includes('big.png')).map(i=>i.naturalWidth)};
    });
    m.width=w; m.errs=errs; results.push(m);
    if (SHOTS) await page.screenshot({path:`${SHOTS}/${LABEL}-${w}.png`});
    await page.close();
  }
  console.log(JSON.stringify(results,null,1));
  await browser.close();
  const bad = results.some(r=>r.pageHScroll||r.anyScrollerOverflow||r.overContainer||r.beyondViewport||r.oversizedIcons||r.errs.length);
  console.log(bad ? 'LAYOUT: FALHOU' : 'LAYOUT: ok');
  process.exit(bad?1:0);
})();

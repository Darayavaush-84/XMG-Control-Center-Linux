// Standalone offscreen benchmark for the E20. No hardware controls.
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <iostream>
#include <iomanip>
#include <stdexcept>
#include <string>
#include <vector>
#include <omp.h>
using Clock = std::chrono::steady_clock;
constexpr int width = 1920, height = 1080;
static void check(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}
struct Graphics {
    EGLDisplay display = EGL_NO_DISPLAY;
    EGLSurface surface = EGL_NO_SURFACE;
    EGLContext context = EGL_NO_CONTEXT;
    void init() {
        auto devices = reinterpret_cast<PFNEGLQUERYDEVICESEXTPROC>(eglGetProcAddress("eglQueryDevicesEXT"));
        auto platform = reinterpret_cast<PFNEGLGETPLATFORMDISPLAYEXTPROC>(eglGetProcAddress("eglGetPlatformDisplayEXT"));
        EGLDeviceEXT candidates[16]{};
        EGLint count = 0;
        check(devices && platform && devices(16, candidates, &count), "EGL device enumeration");
        for (int i=0; i<count; ++i) {
            EGLDisplay d = platform(EGL_PLATFORM_DEVICE_EXT,candidates[i],nullptr);
            if (!d || !eglInitialize(d,nullptr,nullptr)) continue;
            const char *vendor = eglQueryString(d,EGL_VENDOR);
            if (vendor && std::strstr(vendor,"NVIDIA")) { display=d; break; }
            eglTerminate(d);
        }
        check(display && eglBindAPI(EGL_OPENGL_ES_API), "NVIDIA EGL display");
        EGLint attrs[]={EGL_SURFACE_TYPE,EGL_PBUFFER_BIT,EGL_RENDERABLE_TYPE,EGL_OPENGL_ES3_BIT,
                       EGL_RED_SIZE,8,EGL_GREEN_SIZE,8,EGL_BLUE_SIZE,8,EGL_NONE};
        EGLConfig config{};
        EGLint n=0;
        check(eglChooseConfig(display,attrs,&config,1,&n) && n==1, "EGL config");
        EGLint dimensions[]={EGL_WIDTH,width,EGL_HEIGHT,height,EGL_NONE};
        surface = eglCreatePbufferSurface(display,config,dimensions);
        EGLint es[]={EGL_CONTEXT_CLIENT_VERSION,3,EGL_NONE};
        context=eglCreateContext(display,config,EGL_NO_CONTEXT,es);
        check(surface && context && eglMakeCurrent(display,surface,surface,context), "EGL context");
        const auto *renderer=reinterpret_cast<const char*>(glGetString(GL_RENDERER));
        check(renderer && std::strstr(renderer,"RTX 2070"), "unexpected renderer");
        std::cerr << renderer << " " << glGetString(GL_VERSION) << " 1920x1080" << std::endl;
    }
    ~Graphics(){
        if (!display) return;
        eglMakeCurrent(display,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT);
        if (context) eglDestroyContext(display,context);
        if (surface) eglDestroySurface(display,surface);
        eglTerminate(display);
    }
};
static GLuint compile(GLenum type,const char *src){
    GLuint s=glCreateShader(type);
    glShaderSource(s,1,&src,nullptr);glCompileShader(s);
    GLint ok=0;glGetShaderiv(s,GL_COMPILE_STATUS,&ok);
    if(!ok){char msg[4096]{};glGetShaderInfoLog(s,sizeof msg,nullptr,msg);throw std::runtime_error(msg);}
    return s;
}
static GLuint shader(){
    auto vert=compile(GL_VERTEX_SHADER,R"(#version 300 es
void main(){ vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0.,1.); }
)");
    auto frag=compile(GL_FRAGMENT_SHADER,R"(#version 300 es
precision highp float;
uniform float time;
out vec4 color;
float field(vec3 p){
    vec2 cell=floor((p.xz+1.)*.5);
    vec2 q=mod(p.xz+1.,2.)-1.;
    float h=.85+.37*sin(cell.x*.73+time)+.29*cos(cell.y*1.05-time*.7);
    vec3 b=abs(vec3(q,p.y-h)) - vec3(.54,.54,h);
    float tower=length(max(b,0.)) + min(max(b.x,max(b.y,b.z)),0.)-.06;
    vec3 lens=vec3(q,p.y-2.*h-.51);
    return min(p.y,min(tower,length(lens)-.38));
}
vec3 normal(vec3 p){
    vec3 e=vec3(.002,0,0);
    return normalize(vec3(field(p+e.xyy)-field(p-e.xyy),
        field(p+e.yxy)-field(p-e.yxy),field(p+e.yyx)-field(p-e.yyx)));
}
vec3 surface(vec2 point){
    vec2 uv=(point-vec2(960.,540.))/540.;
    vec3 eye=vec3(3.*cos(time*.4),4.8,2.*sin(time*.6)+time);
    vec3 f=normalize(vec3(.23*sin(time),-.62,1.));
    vec3 right=normalize(cross(f,vec3(0,1,0)));
    vec3 ray=normalize(f*1.5+right*uv.x+cross(right,f)*uv.y);
    vec3 sun=normalize(vec3(.7,1.,-.36)),sky=vec3(.09,.17,.27);
    float z=.1;
    for(int i=0;i<80;i++){
        float d=field(eye+ray*z);
        if(d<.002 || z>38.)break;
        z+=d*.9;
    }
    vec3 p=eye+ray*z,n=normal(p);
    float occ=0.,shadow=1.;
    for(int i=1;i<=12;i++){
        float s=float(i)*.12;
        occ+=max(0.,s-field(p+n*s))*.08;
        shadow=min(shadow,8.*field(p+sun*s+n*.004)/s);
    }
    vec3 albedo=mix(vec3(.12,.42,.55),vec3(.94,.48,.21),.5+.5*cos(p.y*6.));
    vec3 rgb=albedo*(.14+max(0.,dot(n,sun))*clamp(shadow,0.,1.))*(1.-clamp(occ,0.,.9));
    rgb+=.35*pow(max(0.,dot(reflect(ray,n),sun)),24.);
    return sqrt(mix(rgb,sky,smoothstep(8.,36.,z)));
}
void main(){
    vec2 p=gl_FragCoord.xy;
    vec3 sum=vec3(0);
    for(int k=0;k<4;k++){
        vec2 shift=vec2(float(k%2),float(k/2))*.5-.25;
        sum+=surface(p+shift);
    }
    color=vec4(sum*.25,1.);
}
)");
    GLuint p=glCreateProgram();glAttachShader(p,vert);glAttachShader(p,frag);glLinkProgram(p);
    GLint ok=0;glGetProgramiv(p,GL_LINK_STATUS,&ok);check(ok,"GL link");
    glDeleteShader(vert);glDeleteShader(frag);return p;
}
// Fixed simulation cost per frame. All profiles solve the same particle paths.
static float simulation(int i){
    double sum=0;
    #pragma omp parallel for reduction(+:sum) schedule(static) num_threads(6)
    for (int k=0;k<98304;k++){
        float x=.001f*(k%1024),y=.005f*(k/1024)+.001f*i;
        for(int j=0;j<20;j++){
            x+=.015f*std::sin(y*y+.01f*j); y-=.012f*std::cos(x*x+.003f*j);
        }
        sum+=x*x+y*y;
    }
    return float(sum/98304.);
}
int main(int argc,char **argv) try {
    check(argc==3,"usage: render gpu|mixed <frames>");
    int frames=std::stoi(argv[2]);bool mixed=std::string(argv[1])=="mixed";
    check((mixed || std::string(argv[1])=="gpu") && frames>0 && frames<=6000,"arguments");
    Graphics g;g.init();
    auto program=shader();glUseProgram(program);glViewport(0,0,width,height);
    GLint loc=glGetUniformLocation(program,"time");check(loc>=0,"time");
    omp_set_dynamic(0);
    int warm=std::min(240,frames);
    std::vector<double> ms;ms.reserve(frames);
    double checksum=0;long long image=0;
    auto start=Clock::now();
    for(int i=-warm;i<frames;++i){
        if(mixed) checksum+=simulation(i);
        glUniform1f(loc,float(i)*.007f);
        glDrawArrays(GL_TRIANGLES,0,3);glFinish();
        auto end=Clock::now();
        check(glGetError()==GL_NO_ERROR,"GL frame");
        if(i>=0) ms.push_back(std::chrono::duration<double,std::milli>(end-start).count());
        start=end;
        if(i==-1 || i==frames-1){
            long long pixels=0;
            for(int j=1;j<=6;j++){
                unsigned char rgba[4]{};
                glReadPixels(width*j/7,height*j/7,1,1,GL_RGBA,GL_UNSIGNED_BYTE,rgba);
                check(glGetError()==GL_NO_ERROR && rgba[3]==255,"pixel readback");
                pixels=pixels*31+rgba[0]+rgba[1]*3+rgba[2]*5;
            }
            check(pixels>0,"empty image");
            if(i<0){image=pixels;start=Clock::now();std::cerr<<"START "<<start.time_since_epoch().count()<<std::endl;}
            else {check(image!=pixels,"static image");std::cerr<<"END "<<end.time_since_epoch().count()
                <<" pixels "<<pixels<<" physics "<<checksum<<std::endl;}
        }
    }
    glDeleteProgram(program);
    std::cout<<std::fixed<<std::setprecision(6);
    for(double dt:ms)std::cout<<dt<<"\n";
    return 0;
} catch(const std::exception& e){std::cerr<<e.what()<<std::endl;return 1;}


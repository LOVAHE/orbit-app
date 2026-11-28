#ifndef ORBIT_LOCAL_H
#define ORBIT_LOCAL_H

char *orbit_start(const char *config_json);
void orbit_free(char *text);
void orbit_stop(void);
char *orbit_resume(void);

#endif

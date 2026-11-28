#ifndef ORBIT_LOCAL_H
#define ORBIT_LOCAL_H

char *_Nullable orbit_start(const char *_Nonnull config_json);
void orbit_free(char *_Nullable text);
void orbit_stop(void);
char *_Nullable orbit_resume(void);

#endif

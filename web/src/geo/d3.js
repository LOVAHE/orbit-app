import { geoDistance, geoEquirectangular, geoGraticule10, geoInterpolate, geoOrthographic, geoPath } from "d3-geo";
import { drag } from "d3-drag";
import { select } from "d3-selection";
import { interpolateRgb } from "d3-interpolate";
import { feature } from "topojson-client";

window.d3 = { geoDistance, geoEquirectangular, geoGraticule10, geoInterpolate, geoOrthographic, geoPath, drag, select, interpolateRgb };
window.topojson = { feature };
